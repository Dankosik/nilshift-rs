use std::{io, pin::pin, sync::Arc, time::Duration};

use axum::{Router, middleware};
use tokio::{
    net::{TcpListener, TcpStream},
    sync::{Semaphore, watch},
    task::JoinSet,
    time::{Instant, sleep_until, timeout_at},
};

use crate::{
    admission::{RequestLimits, admit},
    http1::{self, Http1Timeouts},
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
pub struct InvalidLimits;

#[derive(Debug, PartialEq, Eq)]
pub enum ServerError {
    NonLoopback,
    Listener(io::ErrorKind),
    DrainTimeout,
    DrainTimeoutAfterListenerFailure(io::ErrorKind),
}

pub struct Server {
    app: Router,
    transport: Transport,
    max_connections: usize,
    timeouts: Http1Timeouts,
    withdraw: Duration,
    drain: Duration,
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
        let durations = [header_timeout, request_timeout, write_timeout, idle_timeout];
        let handshake = match transport {
            Transport::Loopback => None,
            #[cfg(feature = "tls")]
            Transport::Tls {
                config,
                handshake_timeout,
            } => {
                if config
                    .alpn_protocols
                    .iter()
                    .any(|protocol| protocol != b"http/1.1")
                {
                    return Err(InvalidLimits);
                }
                Some(*handshake_timeout)
            }
        };
        if max_connections == 0
            || max_body_bytes == 0
            || !(1..=Semaphore::MAX_PERMITS).contains(&max_in_flight)
            || durations
                .into_iter()
                .chain(handshake)
                .any(|d| d.is_zero() || now.checked_add(d).is_none())
            || drain.is_zero()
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
        let request_limits = RequestLimits {
            request_timeout: limits.request_timeout,
            max_body_bytes: limits.max_body_bytes,
        };
        let app = observe(with_fallbacks(app).layer(middleware::from_fn_with_state(
            (request_slots.clone(), request_limits),
            admit,
        )));
        Ok(Self {
            app,
            transport,
            max_connections: limits.max_connections,
            timeouts: Http1Timeouts {
                header_timeout: limits.header_timeout,
                write_timeout: limits.write_timeout,
                idle_timeout: limits.idle_timeout,
            },
            withdraw: limits.withdraw,
            drain: limits.drain,
            request_slots,
        })
    }

    pub async fn serve(
        self,
        listener: TcpListener,
        shutdown_signal_at: impl Future<Output = Instant>,
    ) -> Result<(), ServerError> {
        match &self.transport {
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
        let mut withdrawal_deadline = None;
        let listener_error = {
            let mut withdrawal = pin!(async {
                let received_at = shutdown_signal_at.await;
                self.request_slots.close();
                let deadline = received_at + self.withdraw;
                withdrawal_deadline = Some(deadline);
                sleep_until(deadline).await;
            });
            loop {
                let accepted = tokio::select! {
                    biased;
                    _ = &mut withdrawal => break None,
                    _ = connections.join_next(), if !connections.is_empty() => continue,
                    result = listener.accept(), if connections.len() < self.max_connections => result,
                };
                match accepted {
                    Ok((socket, _)) => {
                        connections.spawn(connection(
                            socket,
                            self.app.clone(),
                            self.transport.clone(),
                            self.timeouts,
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
                        self.request_slots.close();
                        break Some(error.kind());
                    }
                }
            }
        };
        let drain_deadline = withdrawal_deadline.unwrap_or_else(Instant::now) + self.drain;
        drop(listener);
        drop(drain_tx);
        match (
            drained_by(connections, drain_deadline).await,
            listener_error,
        ) {
            (true, None) => Ok(()),
            (true, Some(kind)) => Err(ServerError::Listener(kind)),
            (false, None) => Err(ServerError::DrainTimeout),
            (false, Some(kind)) => Err(ServerError::DrainTimeoutAfterListenerFailure(kind)),
        }
    }
}

async fn drained_by(mut connections: JoinSet<Instant>, deadline: Instant) -> bool {
    while !connections.is_empty() {
        match timeout_at(deadline, connections.join_next()).await {
            Ok(Some(Ok(finished))) if finished >= deadline => return false,
            Err(_) => return false,
            _ => {}
        }
    }
    true
}

async fn connection(
    socket: TcpStream,
    app: Router,
    transport: Transport,
    timeouts: Http1Timeouts,
    drain_rx: watch::Receiver<()>,
) -> Instant {
    match transport {
        Transport::Loopback => http1::serve(socket, app, timeouts, drain_rx).await,
        #[cfg(feature = "tls")]
        Transport::Tls {
            config,
            handshake_timeout,
        } => {
            let mut drain_rx = drain_rx;
            let acceptor = tokio_rustls::TlsAcceptor::from(config);
            let deadline = Instant::now() + handshake_timeout;
            let handshake = timeout_at(deadline, acceptor.accept(socket));
            tokio::select! {
                _ = drain_rx.changed() => {}
                result = handshake => {
                    if let Ok(Ok(stream)) = result && Instant::now() < deadline {
                        http1::serve(stream, app, timeouts, drain_rx).await;
                    }
                }
            }
        }
    }
    Instant::now()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(feature = "tls")]
    #[test]
    fn custom_tls_accepts_only_http11_or_empty_alpn() {
        use rustls::{
            ServerConfig, crypto::aws_lc_rs, server::ResolvesServerCertUsingSni, version::TLS13,
        };

        let config = ServerConfig::builder_with_provider(aws_lc_rs::default_provider().into())
            .with_protocol_versions(&[&TLS13])
            .unwrap()
            .with_no_client_auth()
            .with_cert_resolver(Arc::new(ResolvesServerCertUsingSni::new()));
        let limits = Limits {
            max_connections: 1,
            max_in_flight: 1,
            max_body_bytes: 64,
            header_timeout: Duration::from_secs(1),
            request_timeout: Duration::from_secs(1),
            write_timeout: Duration::from_secs(1),
            idle_timeout: Duration::from_secs(1),
            withdraw: Duration::ZERO,
            drain: Duration::from_secs(2),
        };
        let make_server = |protocols: &[&str]| {
            let mut config = config.clone();
            config.alpn_protocols = protocols.iter().map(|p| p.as_bytes().to_vec()).collect();
            let transport = Transport::Tls {
                config: Arc::new(config),
                handshake_timeout: Duration::from_secs(1),
            };
            Server::new(Router::new(), transport, limits, std::convert::identity)
        };
        assert!(make_server(&[]).is_ok());
        assert!(make_server(&["http/1.1"]).is_ok());
        assert_eq!(make_server(&["http/1.1", "h2"]).err(), Some(InvalidLimits));
    }

    #[tokio::test]
    async fn drain_uses_completion_time_even_when_the_supervisor_resumes_late() {
        let cutoff = Instant::now();
        for (finished, expected) in [(cutoff - Duration::from_millis(1), true), (cutoff, false)] {
            let mut connections = JoinSet::new();
            let task = connections.spawn(async move { finished });
            while !task.is_finished() {
                tokio::task::yield_now().await;
            }
            assert_eq!(drained_by(connections, cutoff).await, expected);
        }
    }
}
