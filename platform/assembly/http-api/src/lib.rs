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

enum StartupFailure {
    Config(config::Error),
    InvalidArguments,
    RuntimeInitFailed,
    SigtermRegistrationFailed,
    SigintRegistrationFailed,
    #[cfg(feature = "otlp")]
    OtlpInitFailed,
    #[cfg(not(feature = "otlp"))]
    UnsupportedOtlp,
    #[cfg(not(feature = "tls"))]
    UnsupportedTls,
    BindFailed,
    AddressFailed,
    #[cfg(feature = "tls")]
    InvalidIdentity,
    #[cfg(feature = "otlp")]
    InvalidTrust,
}

impl StartupFailure {
    #[cfg(feature = "otlp")]
    fn from_otlp(error: telemetry::ExportError) -> Self {
        use telemetry::ExportError;

        match error {
            ExportError::Endpoint => config::Error::invalid(config::Otlp::ENDPOINT_FIELD).into(),
            ExportError::Trust => Self::InvalidTrust,
            ExportError::Initialization => Self::OtlpInitFailed,
        }
    }

    fn diagnostic(self) -> (&'static str, &'static str) {
        const INIT_FAILED: &str = "init_failed";
        #[cfg(not(all(feature = "tls", feature = "otlp")))]
        const UNSUPPORTED_FEATURE: &str = "unsupported_feature";

        match self {
            Self::Config(error) => (error.class(), error.field()),
            Self::InvalidArguments => ("invalid_arguments", CONFIG_FLAG),
            Self::RuntimeInitFailed => (INIT_FAILED, "runtime"),
            Self::SigtermRegistrationFailed => (INIT_FAILED, "SIGTERM"),
            Self::SigintRegistrationFailed => (INIT_FAILED, "SIGINT"),
            #[cfg(feature = "otlp")]
            Self::OtlpInitFailed => (INIT_FAILED, config::Otlp::SECTION_FIELD),
            #[cfg(not(feature = "otlp"))]
            Self::UnsupportedOtlp => (UNSUPPORTED_FEATURE, config::Otlp::SECTION_FIELD),
            #[cfg(not(feature = "tls"))]
            Self::UnsupportedTls => (UNSUPPORTED_FEATURE, config::Transport::MODE_FIELD),
            Self::BindFailed => ("bind_failed", config::Server::LISTEN_FIELD),
            Self::AddressFailed => ("address_failed", config::Server::LISTEN_FIELD),
            #[cfg(feature = "tls")]
            Self::InvalidIdentity => ("invalid_identity", config::Transport::SECTION_FIELD),
            #[cfg(feature = "otlp")]
            Self::InvalidTrust => ("invalid_trust", config::Otlp::CA_FILE_FIELD),
        }
    }
}

impl From<config::Error> for StartupFailure {
    fn from(error: config::Error) -> Self {
        Self::Config(error)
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
            Self::Stopped(result) => {
                let (outcome, exit) = match result {
                    Ok(()) => (StopOutcome::Drained, ExitCode::SUCCESS),
                    Err(ServerError::DrainTimeout) => {
                        (StopOutcome::DrainTimeout, ExitCode::FAILURE)
                    }
                    Err(ServerError::DrainTimeoutAfterListenerFailure(kind)) => (
                        StopOutcome::DrainTimeoutAfterListenerFailure(kind),
                        ExitCode::FAILURE,
                    ),
                    Err(ServerError::Listener(kind)) => {
                        (StopOutcome::ListenerFailed(kind), ExitCode::FAILURE)
                    }
                    Err(ServerError::NonLoopback) => {
                        (StopOutcome::InvalidServer, ExitCode::FAILURE)
                    }
                };
                telemetry::stopped(service, outcome);
                exit
            }
            Self::StartupFailed(error) => {
                let (class, field) = error.diagnostic();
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
    let run = panic::catch_unwind(panic::AssertUnwindSafe(|| {
        run_server(service, load, router)
    }));
    let (exit, end) = match run {
        Ok(Ok(done)) => (done.outcome.report(service), done.diagnostics_deadline),
        Ok(Err(error)) => {
            let exit = Outcome::StartupFailed(error).report(service);
            (exit, Instant::now() + Duration::from_millis(100))
        }
        Err(payload) => {
            diagnostics.shutdown(std::time::Instant::now() + Duration::from_millis(100));
            panic::resume_unwind(payload)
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
    let path = config_path(env::args_os().skip(1)).ok_or(StartupFailure::InvalidArguments)?;
    let config::Config {
        server,
        transport: transport_config,
        shutdown,
        otlp,
        product,
    } = load(&path)?;
    let transport = configure_transport(transport_config)?;
    let (listen, limits) = server_settings(server, &shutdown);
    let runtime = Runtime::new().map_err(|_| StartupFailure::RuntimeInitFailed)?;
    let telemetry = configure_telemetry(service, otlp, runtime.handle())?;
    let run = runtime.block_on(async {
        let server_app = Server::new(router(product), transport, limits, |app| {
            telemetry.observe(app, web::was_admission_rejected)
        })
        .map_err(|_| config::Error::invalid(config::Server::SECTION_FIELD))?;
        let mut term = signal(SignalKind::terminate())
            .map_err(|_| StartupFailure::SigtermRegistrationFailed)?;
        let mut interrupt = signal(SignalKind::interrupt())
            .map_err(|_| StartupFailure::SigintRegistrationFailed)?;
        let listener = TcpListener::bind(listen)
            .await
            .map_err(|_| StartupFailure::BindFailed)?;
        let address = listener
            .local_addr()
            .map_err(|_| StartupFailure::AddressFailed)?;
        telemetry::started(service, address.port());
        let mut shutdown_deadline = None;
        let shutdown_signal_at = async {
            tokio::select! {
                _ = term.recv() => {}
                _ = interrupt.recv() => {}
            }
            let received_at = Instant::now();
            shutdown_deadline = Some(received_at + shutdown.total_budget());
            received_at
        };
        let server_result = server_app.serve(listener, shutdown_signal_at).await;
        Ok((server_result, shutdown_deadline))
    });
    let cleanup_started = Instant::now();
    let (outcome, shutdown_deadline) = match run {
        Ok((result, deadline)) => (Outcome::Stopped(result), deadline),
        Err(error) => (Outcome::StartupFailed(error), None),
    };
    let deadlines = cleanup_deadlines(cleanup_started, shutdown.cleanup, shutdown_deadline);
    #[cfg(feature = "otlp")]
    runtime.block_on(telemetry.shutdown(deadlines.runtime));
    runtime.shutdown_timeout(deadlines.runtime.saturating_duration_since(Instant::now()));
    Ok(RuntimeExit {
        outcome,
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
    otlp_config: Option<config::Otlp>,
    _handle: &Handle,
) -> Result<telemetry::Telemetry, StartupFailure> {
    match otlp_config {
        None => Ok(telemetry::Telemetry::local(service)),
        #[cfg(not(feature = "otlp"))]
        Some(_) => Err(StartupFailure::UnsupportedOtlp),
        #[cfg(feature = "otlp")]
        Some(otlp) => {
            const MAX_CA_PEM_BYTES: usize = 64 * 1024;
            let ca = config::read_regular_file(
                &otlp.ca_file,
                MAX_CA_PEM_BYTES,
                config::Otlp::CA_FILE_FIELD,
            )?;
            telemetry::Telemetry::otlp(service, &otlp.endpoint, &ca, otlp.export_timeout, _handle)
                .map_err(StartupFailure::from_otlp)
        }
    }
}

fn configure_transport(transport_config: config::Transport) -> Result<Transport, StartupFailure> {
    match transport_config {
        config::Transport::Loopback {} => Ok(Transport::Loopback),
        #[cfg(not(feature = "tls"))]
        config::Transport::Tls { .. } => Err(StartupFailure::UnsupportedTls),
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
            let config =
                tls::server_config(&chain, &key).map_err(|_| StartupFailure::InvalidIdentity)?;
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
    fn initialization_failures_identify_the_failed_component() {
        for (failure, field) in [
            (StartupFailure::RuntimeInitFailed, "runtime"),
            (StartupFailure::SigtermRegistrationFailed, "SIGTERM"),
            (StartupFailure::SigintRegistrationFailed, "SIGINT"),
            #[cfg(feature = "otlp")]
            (
                StartupFailure::from_otlp(telemetry::ExportError::Initialization),
                "telemetry.otlp",
            ),
        ] {
            assert_eq!(failure.diagnostic(), ("init_failed", field));
        }
    }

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
