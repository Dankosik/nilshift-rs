use std::{
    io,
    pin::{Pin, pin},
    task::{Context, Poll},
};

use axum::Router;
use hyper::{server::conn::http1::Builder, service::service_fn};
use hyper_util::rt::TokioIo;
use tokio::{
    io::{AsyncRead, AsyncWrite, ReadBuf},
    sync::watch,
    time::{Instant, sleep_until},
};
use tower::ServiceExt;

use crate::Limits;

pub(super) async fn serve(
    stream: impl AsyncRead + AsyncWrite + Unpin,
    app: Router,
    limits: Limits,
    mut drain_rx: watch::Receiver<()>,
) {
    let (phase_tx, phase_rx) =
        watch::channel(Phase::Headers(Instant::now() + limits.header_timeout));
    let stream = PhaseTrackingStream {
        stream,
        phase_tx: &phase_tx,
        limits,
    };
    let service = service_fn(|request| async {
        phase_tx.send_replace(Phase::Processing);
        let response = app.clone().oneshot(request).await;
        phase_tx.send_replace(Phase::Writing(Instant::now() + limits.write_timeout));
        response
    });
    let connection = Builder::new()
        .header_read_timeout(None)
        .max_header_size(32 * 1024)
        .serve_connection(TokioIo::new(stream), service);
    let mut connection = pin!(connection);
    let serve = async {
        tokio::select! {
            _ = &mut connection => return,
            _ = drain_rx.changed() => connection.as_mut().graceful_shutdown(),
        }
        let _ = connection.await;
    };
    tokio::select! {
        biased;
        _ = watch_phase_deadlines(phase_rx) => {}
        _ = serve => {}
    }
}

#[derive(Clone, Copy)]
enum Phase {
    Headers(Instant),
    Processing,
    Writing(Instant),
    Idle(Instant),
}

struct PhaseTrackingStream<'a, T> {
    stream: T,
    phase_tx: &'a watch::Sender<Phase>,
    limits: Limits,
}

async fn watch_phase_deadlines(mut phase_rx: watch::Receiver<Phase>) {
    loop {
        let phase = *phase_rx.borrow_and_update();
        let changed = match phase {
            Phase::Processing => phase_rx.changed().await,
            Phase::Headers(until) | Phase::Writing(until) | Phase::Idle(until) => {
                tokio::select! {
                    biased;
                    result = phase_rx.changed() => result,
                    _ = sleep_until(until) => return,
                }
            }
        };
        if changed.is_err() {
            return;
        }
    }
}

impl<T: AsyncRead + Unpin> AsyncRead for PhaseTrackingStream<'_, T> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let start = buf.filled().len();
        let result = Pin::new(&mut self.stream).poll_read(cx, buf);
        if buf.filled().len() > start && matches!(*self.phase_tx.borrow(), Phase::Idle(_)) {
            self.phase_tx
                .send_replace(Phase::Headers(Instant::now() + self.limits.header_timeout));
        }
        result
    }
}

impl<T: AsyncWrite + Unpin> AsyncWrite for PhaseTrackingStream<'_, T> {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.stream).poll_write(cx, buf)
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        let result = Pin::new(&mut self.stream).poll_flush(cx);
        if result.is_ready() && matches!(*self.phase_tx.borrow(), Phase::Writing(_)) {
            self.phase_tx
                .send_replace(Phase::Idle(Instant::now() + self.limits.idle_timeout));
        }
        result
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.stream).poll_shutdown(cx)
    }
}
