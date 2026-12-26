use std::{io, pin::pin, sync::Arc, time::Duration};

use axum::{Router, middleware};
use hyper::{server::conn::http1, service::service_fn};
use hyper_util::rt::TokioIo;
use tokio::{
    io::{AsyncRead, AsyncWrite},
    net::{TcpListener, TcpStream},
    sync::{Semaphore, watch},
    task::JoinSet,
    time::{Instant, sleep_until, timeout_at},
};
use tower::ServiceExt;

use crate::{
    admission::admit,
    transfer::{Phase, Transfer, expired},
    with_fallbacks,
};

#[derive(Clone, Copy)]
pub struct Limits {
    pub max_connections: usize,
    pub max_in_flight: usize,
    pub max_body_bytes: usize,
    pub header_timeout: Duration,
    pub request_timeout: Duration,
    pub write_timeout: Duration,
    pub idle_timeout: Duration,
    pub withdraw: Duration,
    pub drain: Duration,
}

#[derive(Clone)]
pub enum Transport {
    Loopback,
    #[cfg(feature = "tls")]
    Tls {
        config: Arc<tokio_rustls::rustls::ServerConfig>,
        handshake_timeout: Duration,
    },
}

#[derive(Debug, PartialEq, Eq)]
pub enum ServerError {
    InvalidLimits,
    NonLoopback,
    Accept(io::ErrorKind),
    DrainTimeout,
}

pub struct Server {
    app: Router,
    transport: Transport,
    limits: Limits,
    slots: Arc<Semaphore>,
}

impl Server {
    pub fn new(
        app: Router,
        transport: Transport,
        limits: Limits,
        observe: impl FnOnce(Router) -> Router,
    ) -> Result<Self, ServerError> {
        let now = Instant::now();
        let durations = [
            limits.header_timeout,
            limits.request_timeout,
            limits.write_timeout,
            limits.idle_timeout,
            limits.drain,
        ];
        let handshake = match &transport {
            Transport::Loopback => None,
            #[cfg(feature = "tls")]
            Transport::Tls {
                handshake_timeout, ..
            } => Some(*handshake_timeout),
        };
        if limits.max_connections == 0
            || limits.max_body_bytes == 0
            || !(1..=Semaphore::MAX_PERMITS).contains(&limits.max_in_flight)
            || durations
                .into_iter()
                .chain(handshake)
                .any(|d| d.is_zero() || now.checked_add(d).is_none())
            || now
                .checked_add(limits.withdraw)
                .and_then(|start| start.checked_add(limits.drain))
                .is_none()
        {
            return Err(ServerError::InvalidLimits);
        }
        let slots = Arc::new(Semaphore::new(limits.max_in_flight));
        let app = observe(with_fallbacks(app).layer(middleware::from_fn_with_state(
            (slots.clone(), limits),
            admit,
        )));
        Ok(Self {
            app,
            transport,
            limits,
            slots,
        })
    }

    pub async fn serve(
        self,
        listener: TcpListener,
        shutdown: impl Future<Output = Instant>,
    ) -> Result<(), ServerError> {
        let Self {
            app,
            transport,
            limits,
            slots,
        } = self;
        if matches!(transport, Transport::Loopback)
            && !listener
                .local_addr()
                .map_err(|error| ServerError::Accept(error.kind()))?
                .ip()
                .is_loopback()
        {
            return Err(ServerError::NonLoopback);
        }
        let (drain, draining) = watch::channel(());
        let mut connections = JoinSet::new();
        let mut withdraw = pin!(async {
            let signal = shutdown.await;
            slots.close();
            let deadline = signal + limits.withdraw;
            sleep_until(deadline).await;
            deadline
        });
        let (drain_start, outcome) = loop {
            tokio::select! {
                biased;
                deadline = &mut withdraw => break (deadline, Ok(())),
                _ = connections.join_next(), if !connections.is_empty() => {}
                socket = listener.accept(), if connections.len() < limits.max_connections => {
                    match socket {
                        Ok((socket, _)) => {
                            connections.spawn(connection(socket, app.clone(), transport.clone(), limits, draining.clone()));
                        }
                        Err(error) if matches!(error.kind(), io::ErrorKind::ConnectionAborted | io::ErrorKind::ConnectionReset | io::ErrorKind::Interrupted) => continue,
                        Err(error) => {
                            slots.close();
                            break (Instant::now(), Err(ServerError::Accept(error.kind())));
                        }
                    }
                }
            }
        };
        drop(listener);
        drop(drain);
        timeout_at(drain_start + limits.drain, async {
            while connections.join_next().await.is_some() {}
        })
        .await
        .map_err(|_| ServerError::DrainTimeout)?;
        outcome
    }
}

async fn connection(
    socket: TcpStream,
    app: Router,
    transport: Transport,
    limits: Limits,
    draining: watch::Receiver<()>,
) {
    match transport {
        Transport::Loopback => http(socket, app, limits, draining).await,
        #[cfg(feature = "tls")]
        Transport::Tls {
            config,
            handshake_timeout,
        } => {
            let mut draining = draining;
            let acceptor = tokio_rustls::TlsAcceptor::from(config);
            let handshake = tokio::time::timeout(handshake_timeout, acceptor.accept(socket));
            tokio::select! {
                _ = draining.changed() => {}
                result = handshake => {
                    if let Ok(Ok(stream)) = result {
                        http(stream, app, limits, draining).await;
                    }
                }
            }
        }
    }
}

async fn http(
    stream: impl AsyncRead + AsyncWrite + Unpin,
    app: Router,
    limits: Limits,
    mut draining: watch::Receiver<()>,
) {
    let (phase, phases) = watch::channel(Phase::Headers(Instant::now() + limits.header_timeout));
    let stream = Transfer {
        stream,
        phase: &phase,
        limits,
    };
    let service = service_fn(|request| async {
        phase.send_replace(Phase::Processing);
        let response = app.clone().oneshot(request).await;
        phase.send_replace(Phase::Writing(Instant::now() + limits.write_timeout));
        response
    });
    let connection = http1::Builder::new()
        .header_read_timeout(None)
        .max_header_size(32 * 1024)
        .serve_connection(TokioIo::new(stream), service);
    let mut connection = pin!(connection);
    let serve = async {
        tokio::select! {
            _ = &mut connection => return,
            _ = draining.changed() => connection.as_mut().graceful_shutdown(),
        }
        let _ = connection.await;
    };
    tokio::select! {
        biased;
        _ = expired(phases) => {}
        _ = serve => {}
    }
}
