use std::{
    env,
    ffi::OsString,
    net::SocketAddr,
    panic,
    path::{Path, PathBuf},
    process::ExitCode,
    time::Duration,
};

use axum::Router;
use serde::de::DeserializeOwned;
use telemetry::StopOutcome;
use tokio::{
    net::TcpListener,
    runtime::{Handle, Runtime},
    signal::unix::{SignalKind, signal},
    time::Instant,
};
use web::{Limits, Server, ServerError, Transport};

const CONFIG_FLAG: &str = "--config";

pub fn run(service: &'static str, router: impl FnOnce() -> Router) -> ExitCode {
    process(service, config::load, |()| router())
}

pub fn run_with_product<P: DeserializeOwned>(
    service: &'static str,
    router: impl FnOnce(P) -> Router,
) -> ExitCode {
    process(service, config::load_with_product, router)
}

struct StartupFailure {
    class: &'static str,
    field: &'static str,
}

impl StartupFailure {
    fn init_failed(field: &'static str) -> Self {
        Self {
            class: "init_failed",
            field,
        }
    }

    #[cfg(not(all(feature = "tls", feature = "otlp")))]
    fn unsupported_feature(field: &'static str) -> Self {
        Self {
            class: "unsupported_feature",
            field,
        }
    }
}

impl From<config::Error> for StartupFailure {
    fn from(config::Error { class, field }: config::Error) -> Self {
        Self { class, field }
    }
}

struct RuntimeExit {
    outcome: Outcome,
    diagnostics_deadline: Instant,
}

struct CleanupDeadlines {
    runtime: Instant,
    diagnostics: Instant,
}

enum Outcome {
    StartupFailed(StartupFailure),
    Stopped(Result<(), ServerError>),
}

impl Outcome {
    fn report(self, service: &'static str) -> ExitCode {
        match self {
            Self::Stopped(Ok(())) => {
                telemetry::stopped(service, StopOutcome::Drained);
                ExitCode::SUCCESS
            }
            Self::Stopped(Err(error)) => {
                let outcome = match error {
                    ServerError::DrainTimeout => StopOutcome::DrainTimeout,
                    ServerError::Listener(kind) => StopOutcome::ListenerFailed(kind),
                    ServerError::NonLoopback => StopOutcome::InvalidServer,
                };
                telemetry::stopped(service, outcome);
                ExitCode::FAILURE
            }
            Self::StartupFailed(StartupFailure { class, field }) => {
                telemetry::startup_failed(service, class, Some(field));
                ExitCode::FAILURE
            }
        }
    }
}

fn process<P>(
    service: &'static str,
    load: fn(&Path) -> Result<config::Config<P>, config::Error>,
    router: impl FnOnce(P) -> Router,
) -> ExitCode {
    panic::set_hook(Box::new(move |_| telemetry::panicked(service)));
    let Ok(diagnostics) = telemetry::install() else {
        return ExitCode::FAILURE;
    };
    let (exit, end) = match run_server(service, load, router) {
        Ok(done) => (done.outcome.report(service), done.diagnostics_deadline),
        Err(error) => {
            let exit = Outcome::StartupFailed(error).report(service);
            (exit, Instant::now() + Duration::from_millis(100))
        }
    };
    diagnostics.shutdown(end.into_std());
    exit
}

fn config_path(mut args: impl Iterator<Item = OsString>) -> Option<PathBuf> {
    let flag = args.next()?;
    let path = args.next()?;
    (flag == CONFIG_FLAG && !path.is_empty() && path != CONFIG_FLAG && args.next().is_none())
        .then(|| path.into())
}

fn run_server<P>(
    service: &'static str,
    load: fn(&Path) -> Result<config::Config<P>, config::Error>,
    router: impl FnOnce(P) -> Router,
) -> Result<RuntimeExit, StartupFailure> {
    let path = config_path(env::args_os().skip(1)).ok_or(StartupFailure {
        class: "invalid_arguments",
        field: CONFIG_FLAG,
    })?;
    let config::Config {
        server,
        transport: profile,
        shutdown,
        otlp,
        product,
    } = load(&path)?;
    let transport = configure_transport(profile)?;
    let (listen, limits) = server_settings(server, &shutdown);
    let runtime = Runtime::new().map_err(|_| StartupFailure::init_failed("runtime"))?;
    let telemetry = configure_telemetry(service, otlp, runtime.handle())?;
    let mut shutdown_deadline = None;
    let outcome = runtime.block_on(async {
        let server_app = Server::new(router(product), transport, limits, |app| {
            telemetry.observe(app, web::was_admission_rejected)
        })
        .map_err(|_| config::Error::invalid(config::Server::SECTION_FIELD))?;
        let mut term =
            signal(SignalKind::terminate()).map_err(|_| StartupFailure::init_failed("SIGTERM"))?;
        let mut interrupt =
            signal(SignalKind::interrupt()).map_err(|_| StartupFailure::init_failed("SIGINT"))?;
        let listener = TcpListener::bind(listen)
            .await
            .map_err(|_| StartupFailure {
                class: "bind_failed",
                field: config::Server::LISTEN_FIELD,
            })?;
        let address = listener.local_addr().map_err(|_| StartupFailure {
            class: "address_failed",
            field: config::Server::LISTEN_FIELD,
        })?;
        telemetry::started(service, address.port());
        let shutdown_signal_at = async {
            tokio::select! {
                _ = term.recv() => {}
                _ = interrupt.recv() => {}
            }
            let received_at = Instant::now();
            shutdown_deadline = Some(received_at + shutdown.total_budget());
            received_at
        };
        Ok(Outcome::Stopped(
            server_app.serve(listener, shutdown_signal_at).await,
        ))
    });
    let deadlines = cleanup_deadlines(Instant::now(), shutdown.cleanup, shutdown_deadline);
    #[cfg(feature = "otlp")]
    runtime.block_on(telemetry.shutdown(deadlines.runtime));
    runtime.shutdown_timeout(deadlines.runtime.saturating_duration_since(Instant::now()));
    Ok(RuntimeExit {
        outcome: outcome.unwrap_or_else(Outcome::StartupFailed),
        diagnostics_deadline: deadlines.diagnostics,
    })
}

fn server_settings(server: config::Server, shutdown: &config::Shutdown) -> (SocketAddr, Limits) {
    let config::Server {
        listen,
        max_connections,
        max_in_flight,
        max_body_bytes,
        header_timeout,
        request_timeout,
        write_timeout,
        idle_timeout,
    } = server;
    let limits = Limits {
        max_connections: max_connections.get(),
        max_in_flight: max_in_flight.get(),
        max_body_bytes: max_body_bytes.get(),
        header_timeout,
        request_timeout,
        write_timeout,
        idle_timeout,
        withdraw: shutdown.withdraw,
        drain: shutdown.drain,
    };
    (listen, limits)
}

fn cleanup_deadlines(
    now: Instant,
    cleanup_duration: Duration,
    shutdown_deadline: Option<Instant>,
) -> CleanupDeadlines {
    let cleanup_deadline = now + cleanup_duration;
    let diagnostics = shutdown_deadline.map_or(cleanup_deadline, |cap| cap.min(cleanup_deadline));
    let log_reserve =
        (diagnostics.saturating_duration_since(now) / 10).min(Duration::from_millis(20));
    CleanupDeadlines {
        runtime: diagnostics - log_reserve,
        diagnostics,
    }
}

fn configure_telemetry(
    service: &'static str,
    profile: Option<config::Otlp>,
    _handle: &Handle,
) -> Result<telemetry::Telemetry, StartupFailure> {
    match profile {
        None => Ok(telemetry::Telemetry::local(service)),
        #[cfg(not(feature = "otlp"))]
        Some(_) => Err(StartupFailure::unsupported_feature(
            config::Otlp::SECTION_FIELD,
        )),
        #[cfg(feature = "otlp")]
        Some(otlp) => {
            use telemetry::ExportError;
            const MAX_CA_PEM_BYTES: usize = 64 * 1024;
            let ca = config::read_regular_file(
                &otlp.ca_file,
                MAX_CA_PEM_BYTES,
                config::Otlp::CA_FILE_FIELD,
            )?;
            telemetry::Telemetry::otlp(service, &otlp.endpoint, &ca, otlp.export_timeout, _handle)
                .map_err(|error| match error {
                    ExportError::Endpoint => {
                        config::Error::invalid(config::Otlp::ENDPOINT_FIELD).into()
                    }
                    ExportError::Trust => StartupFailure {
                        class: "invalid_trust",
                        field: config::Otlp::CA_FILE_FIELD,
                    },
                    ExportError::Initialization => {
                        StartupFailure::init_failed(config::Otlp::SECTION_FIELD)
                    }
                })
        }
    }
}

fn configure_transport(profile: config::Transport) -> Result<Transport, StartupFailure> {
    match profile {
        config::Transport::Loopback {} => Ok(Transport::Loopback),
        #[cfg(not(feature = "tls"))]
        config::Transport::Tls { .. } => Err(StartupFailure::unsupported_feature(
            config::Transport::MODE_FIELD,
        )),
        #[cfg(feature = "tls")]
        config::Transport::Tls {
            certificate_file,
            private_key_file,
            handshake_timeout,
        } => {
            const MAX_IDENTITY_PEM_BYTES: usize = 64 * 1024;
            let chain = config::read_regular_file(
                &certificate_file,
                MAX_IDENTITY_PEM_BYTES,
                config::Transport::CERTIFICATE_FILE_FIELD,
            )?;
            let key = config::read_regular_file(
                &private_key_file,
                MAX_IDENTITY_PEM_BYTES,
                config::Transport::PRIVATE_KEY_FILE_FIELD,
            )?;
            let config = tls::server_config(&chain, &key).map_err(|_| StartupFailure {
                class: "invalid_identity",
                field: config::Transport::SECTION_FIELD,
            })?;
            Ok(Transport::Tls {
                config: config.into(),
                handshake_timeout,
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleanup_shares_the_remaining_budget_with_local_logs() {
        let now = Instant::now();
        let cleanup = Duration::from_secs(1);
        for cap in [None, Some(now + Duration::from_secs(2))] {
            let deadlines = cleanup_deadlines(now, cleanup, cap);
            assert_eq!(deadlines.diagnostics, now + cleanup);
            assert_eq!(deadlines.runtime, now + Duration::from_millis(980));
        }

        let short = now + Duration::from_micros(15_005);
        let deadlines = cleanup_deadlines(now, cleanup, Some(short));
        assert_eq!(deadlines.diagnostics, short);
        assert_eq!(deadlines.runtime, now + Duration::from_nanos(13_504_500));

        let expired = now - Duration::from_millis(1);
        let deadlines = cleanup_deadlines(now, cleanup, Some(expired));
        assert_eq!(deadlines.diagnostics, expired);
        assert_eq!(deadlines.runtime, expired);
    }

    #[test]
    fn exactly_one_explicit_path() {
        let parse = |args: &[&str]| config_path(args.iter().map(OsString::from));
        assert_eq!(
            parse(&["--config", "my file"]),
            Some(PathBuf::from("my file"))
        );
        assert_eq!(parse(&[]), None);
        assert_eq!(parse(&["--config"]), None);
        assert_eq!(parse(&["--config", ""]), None);
        assert_eq!(parse(&["--config", "--config"]), None);
        assert_eq!(parse(&["--unknown", "file"]), None);
        assert_eq!(parse(&["--config", "file", "--config", "file"]), None);
        assert_eq!(parse(&["--config", "file", "other"]), None);
    }
}
