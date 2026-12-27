use std::{
    io,
    mem::DropGuard,
    pin::{Pin, pin},
    task::{Context, Poll},
    time::Duration,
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

#[derive(Clone, Copy)]
pub(super) struct Http1Timeouts {
    pub(super) header_timeout: Duration,
    pub(super) write_timeout: Duration,
    pub(super) idle_timeout: Duration,
}

pub(super) async fn serve(
    stream: impl AsyncRead + AsyncWrite + Unpin,
    app: Router,
    timeouts: Http1Timeouts,
    mut drain_rx: watch::Receiver<()>,
) {
    let (phase_tx, phase_rx) =
        watch::channel(Phase::Headers(Instant::now() + timeouts.header_timeout));
    let stream = PhaseTrackingStream {
        stream,
        phase_tx: &phase_tx,
        timeouts,
    };
    let service = service_fn(|request| async {
        phase_tx.send_replace(Phase::Processing);
        let response = app.clone().oneshot(request).await?;
        let deadline = Instant::now() + timeouts.write_timeout;
        phase_tx.send_replace(Phase::Writing(deadline));
        Ok::<_, std::convert::Infallible>(response.map(|body| {
            let phase = phase_tx.clone();
            Pin::new(DropGuard::new(body, move |_| {
                phase.send_replace(Phase::Flushing(deadline));
            }))
        }))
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
    Flushing(Instant),
    Idle(Instant),
}

struct PhaseTrackingStream<'a, T> {
    stream: T,
    phase_tx: &'a watch::Sender<Phase>,
    timeouts: Http1Timeouts,
}

async fn watch_phase_deadlines(mut phase_rx: watch::Receiver<Phase>) {
    loop {
        let phase = *phase_rx.borrow_and_update();
        let changed = match phase {
            Phase::Processing => phase_rx.changed().await,
            Phase::Headers(until)
            | Phase::Writing(until)
            | Phase::Flushing(until)
            | Phase::Idle(until) => {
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
            self.phase_tx.send_replace(Phase::Headers(
                Instant::now() + self.timeouts.header_timeout,
            ));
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
        if matches!(result, Poll::Ready(Ok(())))
            && matches!(*self.phase_tx.borrow(), Phase::Flushing(_))
        {
            self.phase_tx
                .send_replace(Phase::Idle(Instant::now() + self.timeouts.idle_timeout));
        }
        result
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.stream).poll_shutdown(cx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{body::Body, http::header, routing::get};
    use tokio::io::{AsyncReadExt, AsyncWriteExt, duplex};

    #[tokio::test(start_paused = true)]
    async fn another_header_fragment_does_not_restart_the_budget() {
        let timeouts = Http1Timeouts {
            header_timeout: Duration::from_secs(1),
            write_timeout: Duration::from_secs(1),
            idle_timeout: Duration::from_secs(5),
        };
        let (mut client, server) = duplex(1024);
        let (_drain, receiver) = watch::channel(());
        let session = serve(server, Router::new(), timeouts, receiver);
        let fragments = async {
            client
                .write_all(b"GET / HTTP/1.1\r\nHost: loc")
                .await
                .unwrap();
            tokio::time::sleep(Duration::from_millis(600)).await;
            client.write_all(b"al").await.unwrap();
            assert_eq!(client.read(&mut [0]).await.unwrap(), 0);
        };
        let start = Instant::now();
        tokio::time::timeout(Duration::from_millis(1200), async {
            tokio::join!(session, fragments);
        })
        .await
        .unwrap();
        assert!(start.elapsed() >= timeouts.header_timeout);
    }

    #[tokio::test(start_paused = true)]
    async fn intermediate_and_final_flush_share_one_write_budget() {
        use futures_util::{StreamExt, stream};

        let app = Router::new().route(
            "/",
            get(|| async {
                let first = vec![1u8; 512 * 1024];
                let last = vec![2u8; 1024 * 1024];
                let length = first.len() + last.len();
                let chunks =
                    stream::once(async { Ok::<_, io::Error>(first) }).chain(stream::once(async {
                        tokio::time::sleep(Duration::from_millis(60)).await;
                        Ok(last)
                    }));
                let body = Body::from_stream(chunks);
                ([(header::CONTENT_LENGTH, length.to_string())], body)
            }),
        );
        let timeouts = Http1Timeouts {
            header_timeout: Duration::from_secs(5),
            write_timeout: Duration::from_millis(100),
            idle_timeout: Duration::from_secs(5),
        };
        let (mut client, server) = duplex(1024 * 1024);
        let (_drain, receiver) = watch::channel(());
        client
            .write_all(b"GET / HTTP/1.1\r\nHost: localhost\r\n\r\n")
            .await
            .unwrap();
        let start = Instant::now();
        tokio::time::timeout(
            Duration::from_millis(130),
            serve(server, app, timeouts, receiver),
        )
        .await
        .unwrap();
        assert!(start.elapsed() >= timeouts.write_timeout);
        let mut partial = Vec::new();
        client.read_to_end(&mut partial).await.unwrap();
        assert!(partial.starts_with(b"HTTP/1.1 200 "));
        assert_eq!(partial.len(), 1024 * 1024);
        assert_eq!(partial.last(), Some(&2));
    }
}
