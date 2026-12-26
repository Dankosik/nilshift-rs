use std::{
    env,
    ffi::OsString,
    panic,
    path::{Path, PathBuf},
    process::ExitCode,
    time::Duration,
};

use axum::Router;
use serde::de::DeserializeOwned;
use tokio::{
    net::TcpListener,
    runtime::Runtime,
    signal::unix::{SignalKind, signal},
    time::Instant,
};
use web::{Limits, Server, ServerError, Transport};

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

struct RuntimeExit {
    outcome: Outcome,
    diagnostics_deadline: Instant,
}

enum Outcome {
    StartupFailed(StartupFailure),
    Stopped(Result<(), ServerError>),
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
    let (outcome, diagnostics_deadline) = match run_server(service, load, router) {
        Ok(exit) => (exit.outcome, Some(exit.diagnostics_deadline)),
        Err(error) => (Outcome::StartupFailed(error), None),
    };
    let exit = match outcome {
        Outcome::Stopped(Ok(())) => {
            telemetry::stopped(service, "drained");
            ExitCode::SUCCESS
        }
        Outcome::Stopped(Err(error)) => {
            let outcome = match error {
                ServerError::DrainTimeout => "drain_timeout",
                ServerError::Accept(_) => "accept_failed",
                ServerError::NonLoopback => "invalid_server",
            };
            telemetry::stopped(service, outcome);
            ExitCode::FAILURE
        }
        Outcome::StartupFailed(StartupFailure { class, field }) => {
            telemetry::startup_failed(service, class, Some(field));
            ExitCode::FAILURE
        }
    };
    let end = diagnostics_deadline.unwrap_or_else(|| Instant::now() + Duration::from_millis(100));
    diagnostics.shutdown(end.into_std());
    exit
}

fn config_path(mut args: impl Iterator<Item = OsString>) -> Option<PathBuf> {
    let flag = args.next()?;
    let path = args.next()?;
    (flag == "--config" && !path.is_empty() && path != "--config" && args.next().is_none())
        .then(|| path.into())
}

fn run_server<P>(
    service: &'static str,
    load: fn(&Path) -> Result<config::Config<P>, config::Error>,
    router: impl FnOnce(P) -> Router,
) -> Result<RuntimeExit, StartupFailure> {
    let path = config_path(env::args_os().skip(1)).ok_or(StartupFailure {
        class: "invalid_arguments",
        field: "--config",
    })?;
    let config::Config {
        server,
        transport: profile,
        shutdown,
        otlp,
        product,
    } = load(&path).map_err(|config::Error { class, field }| StartupFailure { class, field })?;
    let transport = transport(profile)?;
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
    let runtime = Runtime::new().map_err(|_| StartupFailure {
        class: "init_failed",
        field: "runtime",
    })?;
    let telemetry = configure_telemetry(service, otlp, &runtime)?;
    let mut signal_cleanup_cap = None;
    let outcome = runtime.block_on(async {
        let server_app = Server::new(router(product), transport, limits, |app| {
            telemetry.observe(app, web::was_admission_rejected)
        })
        .map_err(|_| StartupFailure {
            class: "invalid_config",
            field: "server",
        })?;
        let mut term = signal(SignalKind::terminate()).map_err(|_| StartupFailure {
            class: "init_failed",
            field: "SIGTERM",
        })?;
        let mut interrupt = signal(SignalKind::interrupt()).map_err(|_| StartupFailure {
            class: "init_failed",
            field: "SIGINT",
        })?;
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
        let stop = async {
            tokio::select! {
                _ = term.recv() => {}
                _ = interrupt.recv() => {}
            }
            let now = Instant::now();
            signal_cleanup_cap = Some(now + shutdown.total_budget());
            now
        };
        Ok(Outcome::Stopped(server_app.serve(listener, stop).await))
    });
    let now = Instant::now();
    let cleanup = now + shutdown.cleanup;
    let diagnostics_deadline = signal_cleanup_cap.map_or(cleanup, |cap| cap.min(cleanup));
    let log_reserve =
        (diagnostics_deadline.saturating_duration_since(now) / 10).min(Duration::from_millis(20));
    let runtime_end = diagnostics_deadline - log_reserve;
    #[cfg(feature = "otlp")]
    runtime.block_on(telemetry.shutdown(runtime_end));
    runtime.shutdown_timeout(runtime_end.saturating_duration_since(Instant::now()));
    Ok(RuntimeExit {
        outcome: outcome.unwrap_or_else(Outcome::StartupFailed),
        diagnostics_deadline,
    })
}

fn configure_telemetry(
    service: &'static str,
    profile: Option<config::Otlp>,
    _runtime: &Runtime,
) -> Result<telemetry::Telemetry, StartupFailure> {
    match profile {
        None => Ok(telemetry::Telemetry::local(service)),
        #[cfg(not(feature = "otlp"))]
        Some(_) => Err(StartupFailure {
            class: "unsupported_feature",
            field: "telemetry.otlp",
        }),
        #[cfg(feature = "otlp")]
        Some(otlp) => {
            use telemetry::ExportError;
            let ca = config::read_file(&otlp.ca_file, 64 * 1024).map_err(|e| StartupFailure {
                class: e.class,
                field: config::Otlp::CA_FILE_FIELD,
            })?;
            telemetry::Telemetry::otlp(
                service,
                &otlp.endpoint,
                &ca,
                otlp.export_timeout,
                _runtime.handle(),
            )
            .map_err(|error| match error {
                ExportError::Endpoint => StartupFailure {
                    class: "invalid_config",
                    field: config::Otlp::ENDPOINT_FIELD,
                },
                ExportError::Trust => StartupFailure {
                    class: "invalid_trust",
                    field: config::Otlp::CA_FILE_FIELD,
                },
                ExportError::Client => StartupFailure {
                    class: "init_failed",
                    field: "telemetry.otlp",
                },
            })
        }
    }
}

fn transport(profile: config::Transport) -> Result<Transport, StartupFailure> {
    match profile {
        config::Transport::Loopback {} => Ok(Transport::Loopback),
        #[cfg(not(feature = "tls"))]
        config::Transport::Tls { .. } => Err(StartupFailure {
            class: "unsupported_feature",
            field: "transport.mode",
        }),
        #[cfg(feature = "tls")]
        config::Transport::Tls {
            certificate_file,
            private_key_file,
            handshake_timeout,
        } => {
            const MAX_IDENTITY_PEM_BYTES: usize = 64 * 1024;
            let chain =
                config::read_file(&certificate_file, MAX_IDENTITY_PEM_BYTES).map_err(|e| {
                    StartupFailure {
                        class: e.class,
                        field: config::Transport::CERTIFICATE_FILE_FIELD,
                    }
                })?;
            let key =
                config::read_file(&private_key_file, MAX_IDENTITY_PEM_BYTES).map_err(|e| {
                    StartupFailure {
                        class: e.class,
                        field: config::Transport::PRIVATE_KEY_FILE_FIELD,
                    }
                })?;
            let config = tls::server_config(&chain, &key).map_err(|_| StartupFailure {
                class: "invalid_identity",
                field: "transport",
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
