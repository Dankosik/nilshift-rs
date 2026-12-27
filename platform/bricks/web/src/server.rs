use std::{io, pin::pin, sync::Arc, time::Duration};

use axum::{Router, middleware};
use tokio::{
    net::{TcpListener, TcpStream},
    sync::{Semaphore, watch},
    task::JoinSet,
    time::{Instant, sleep_until, timeout_at},
};

use crate::{admission::admit, http1, with_fallbacks};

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
pub struct InvalidLimits;

#[derive(Debug, PartialEq, Eq)]
pub enum ServerError {
    NonLoopback,
    Listener(io::ErrorKind),
    DrainTimeout,
}

pub struct Server {
    app: Router,
    transport: Transport,
    limits: Limits,
    request_slots: Arc<Semaphore>,
}

impl Limits {
    fn validate(self, transport: &Transport, now: Instant) -> Result<(), InvalidLimits> {
        let Self {
            max_connections,
            max_in_flight,
            max_body_bytes,
            header_timeout,
            request_timeout,
            write_timeout,
            idle_timeout,
            withdraw,
            drain,
        } = self;
        let durations = [
            header_timeout,
            request_timeout,
            write_timeout,
            idle_timeout,
            drain,
        ];
        let handshake = match transport {
            Transport::Loopback => None,
            #[cfg(feature = "tls")]
            Transport::Tls {
                handshake_timeout, ..
            } => Some(*handshake_timeout),
        };
        if max_connections == 0
            || max_body_bytes == 0
            || !(1..=Semaphore::MAX_PERMITS).contains(&max_in_flight)
            || durations
                .into_iter()
                .chain(handshake)
                .any(|d| d.is_zero() || now.checked_add(d).is_none())
            || now
                .checked_add(withdraw)
                .and_then(|start| start.checked_add(drain))
                .is_none()
        {
            return Err(InvalidLimits);
        }
        Ok(())
    }
}

impl Server {
    pub fn new(
        app: Router,
        transport: Transport,
        limits: Limits,
        observe: impl FnOnce(Router) -> Router,
    ) -> Result<Self, InvalidLimits> {
        limits.validate(&transport, Instant::now())?;
        let request_slots = Arc::new(Semaphore::new(limits.max_in_flight));
        let app = observe(with_fallbacks(app).layer(middleware::from_fn_with_state(
            (request_slots.clone(), limits),
            admit,
        )));
        Ok(Self {
            app,
            transport,
            limits,
            request_slots,
        })
    }

    pub async fn serve(
        self,
        listener: TcpListener,
        shutdown_signal_at: impl Future<Output = Instant>,
    ) -> Result<(), ServerError> {
        let Self {
            app,
            transport,
            limits,
            request_slots,
        } = self;
        match &transport {
            Transport::Loopback => {
                let address = listener
                    .local_addr()
                    .map_err(|error| ServerError::Listener(error.kind()))?;
                if !address.ip().is_loopback() {
                    return Err(ServerError::NonLoopback);
                }
            }
            #[cfg(feature = "tls")]
            Transport::Tls { .. } => {}
        }
        let (drain_tx, drain_rx) = watch::channel(());
        let mut connections = JoinSet::new();
        let mut withdraw = pin!(async {
            let received_at = shutdown_signal_at.await;
            request_slots.close();
            let deadline = received_at + limits.withdraw;
            sleep_until(deadline).await;
            deadline
        });
        let (drain_budget_origin, outcome) = loop {
            let accepted = tokio::select! {
                biased;
                deadline = &mut withdraw => break (deadline, Ok(())),
                _ = connections.join_next(), if !connections.is_empty() => continue,
                result = listener.accept(), if connections.len() < limits.max_connections => result,
            };
            match accepted {
                Ok((socket, _)) => {
                    connections.spawn(connection(
                        socket,
                        app.clone(),
                        transport.clone(),
                        limits,
                        drain_rx.clone(),
                    ));
                }
                Err(error)
                    if matches!(
                        error.kind(),
                        io::ErrorKind::ConnectionAborted
                            | io::ErrorKind::ConnectionReset
                            | io::ErrorKind::Interrupted
                    ) =>
                {
                    continue;
                }
                Err(error) => {
                    request_slots.close();
                    break (Instant::now(), Err(ServerError::Listener(error.kind())));
                }
            }
        };
        drop(listener);
        drop(drain_tx);
        timeout_at(drain_budget_origin + limits.drain, async {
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
    drain_rx: watch::Receiver<()>,
) {
    match transport {
        Transport::Loopback => http1::serve(socket, app, limits, drain_rx).await,
        #[cfg(feature = "tls")]
        Transport::Tls {
            config,
            handshake_timeout,
        } => {
            let mut drain_rx = drain_rx;
            let acceptor = tokio_rustls::TlsAcceptor::from(config);
            let handshake = tokio::time::timeout(handshake_timeout, acceptor.accept(socket));
            tokio::select! {
                _ = drain_rx.changed() => {}
                result = handshake => {
                    if let Ok(Ok(stream)) = result {
                        http1::serve(stream, app, limits, drain_rx).await;
                    }
                }
            }
        }
    }
}
