use std::{
    io,
    pin::Pin,
    task::{Context, Poll},
};

use tokio::{
    io::{AsyncRead, AsyncWrite, ReadBuf},
    sync::watch,
    time::{Instant, sleep_until},
};

use crate::Limits;

#[derive(Clone, Copy)]
pub(super) enum Phase {
    Headers(Instant),
    Processing,
    Writing(Instant),
    Idle(Instant),
}

pub(super) struct Transfer<'a, T> {
    pub stream: T,
    pub phase: &'a watch::Sender<Phase>,
    pub limits: Limits,
}

pub(super) async fn expired(mut phases: watch::Receiver<Phase>) {
    loop {
        let phase = *phases.borrow_and_update();
        let changed = match phase {
            Phase::Processing => phases.changed().await,
            Phase::Headers(until) | Phase::Writing(until) | Phase::Idle(until) => {
                tokio::select! {
                    biased;
                    result = phases.changed() => result,
                    _ = sleep_until(until) => return,
                }
            }
        };
        if changed.is_err() {
            return;
        }
    }
}

impl<T: AsyncRead + Unpin> AsyncRead for Transfer<'_, T> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let start = buf.filled().len();
        let result = Pin::new(&mut self.stream).poll_read(cx, buf);
        if buf.filled().len() > start && matches!(*self.phase.borrow(), Phase::Idle(_)) {
            self.phase
                .send_replace(Phase::Headers(Instant::now() + self.limits.header_timeout));
        }
        result
    }
}

impl<T: AsyncWrite + Unpin> AsyncWrite for Transfer<'_, T> {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.stream).poll_write(cx, buf)
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        let result = Pin::new(&mut self.stream).poll_flush(cx);
        if result.is_ready() && matches!(*self.phase.borrow(), Phase::Writing(_)) {
            self.phase
                .send_replace(Phase::Idle(Instant::now() + self.limits.idle_timeout));
        }
        result
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.stream).poll_shutdown(cx)
    }
}
