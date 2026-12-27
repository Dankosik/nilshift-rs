use std::{
    io::{self, Write},
    sync::{
        Arc,
        mpsc::{Receiver, SyncSender, sync_channel},
    },
    thread,
    time::Instant,
};

use tracing::Subscriber;
use tracing_subscriber::{filter::filter_fn, fmt, layer::SubscriberExt};

use crate::TELEMETRY_TARGET;

const QUEUE_LINES: usize = 256;
const MAX_LINE_BYTES: usize = 4096;

#[must_use]
pub struct Diagnostics {
    lines: Arc<SyncSender<Vec<u8>>>,
    drained: Receiver<()>,
}

pub fn subscriber(
    writer: impl for<'a> fmt::MakeWriter<'a> + Send + Sync + 'static,
) -> impl Subscriber + Send + Sync {
    tracing_subscriber::registry()
        .with(filter_fn(|metadata| {
            matches!(metadata.target(), TELEMETRY_TARGET | "service")
        }))
        .with(
            fmt::layer()
                .json()
                .with_current_span(false)
                .with_writer(writer)
                .log_internal_errors(false),
        )
}

pub fn install() -> io::Result<Diagnostics> {
    let (sender, receiver) = sync_channel::<Vec<u8>>(QUEUE_LINES);
    let (done, drained) = sync_channel(1);
    thread::Builder::new()
        .name("stderr".into())
        .spawn(move || {
            let mut output = io::stderr();
            for line in receiver {
                let _ = output.write_all(&line);
            }
            let _ = done.send(());
        })?;
    let lines = Arc::new(sender);
    let writer = Arc::downgrade(&lines);
    tracing::subscriber::set_global_default(subscriber(move || LineWriter(writer.upgrade())))
        .map_err(io::Error::other)?;
    Ok(Diagnostics { lines, drained })
}

impl Diagnostics {
    pub fn shutdown(self, deadline: Instant) {
        drop(self.lines);
        let _ = self
            .drained
            .recv_timeout(deadline.saturating_duration_since(Instant::now()));
    }
}

struct LineWriter(Option<Arc<SyncSender<Vec<u8>>>>);

impl Write for LineWriter {
    fn write(&mut self, line: &[u8]) -> io::Result<usize> {
        if line.len() <= MAX_LINE_BYTES
            && let Some(lines) = &self.0
        {
            let _ = lines.try_send(line.to_vec());
        }
        Ok(line.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn oversized_events_leave_room_for_the_next_json_line() {
        let (sender, receiver) = sync_channel(1);
        let sender = Arc::new(sender);
        let subscriber = crate::subscriber(move || LineWriter(Some(sender.clone())));
        tracing::subscriber::with_default(subscriber, || {
            tracing::info!(target: "service", message = "x".repeat(4096));
            crate::stopped("example", crate::StopOutcome::Drained);
        });
        let line = receiver.try_recv().unwrap();
        let event: serde_json::Value = serde_json::from_slice(&line).unwrap();
        assert_eq!(event["fields"]["event"], "stopped");
    }
}
