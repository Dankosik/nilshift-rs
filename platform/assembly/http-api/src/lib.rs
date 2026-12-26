use std::{
    env,
    ffi::OsString,
    panic,
    path::{Path, PathBuf},
    process::ExitCode,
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

struct StartupFailure(&'static str, &'static str);

fn process<P>(
    service: &'static str,
    load: fn(&Path) -> Result<config::Config<P>, config::Error>,
    router: impl FnOnce(P) -> Router,
) -> ExitCode {
    panic::set_hook(Box::new(move |_| telemetry::panicked(service)));
    if telemetry::install().is_err() {
        return ExitCode::FAILURE;
    }
    let Some(path) = config_path(env::args_os().skip(1)) else {
        telemetry::startup_failed(service, "invalid_arguments", Some("--config"));
        return ExitCode::FAILURE;
    };
    let settings = match load(&path) {
        Ok(settings) => settings,
        Err(error) => {
            telemetry::startup_failed(service, error.class, Some(error.field));
            return ExitCode::FAILURE;
        }
    };
    match start(service, settings, router) {
        Ok(Ok(())) => {
            telemetry::stopped(service, "drained");
            ExitCode::SUCCESS
        }
        Ok(Err(error)) => {
            let outcome = match error {
                ServerError::DrainTimeout => "drain_timeout",
                ServerError::Accept(_) => "accept_failed",
                ServerError::InvalidLimits | ServerError::NonLoopback => "invalid_server",
            };
            telemetry::stopped(service, outcome);
            ExitCode::FAILURE
        }
        Err(StartupFailure(class, field)) => {
            telemetry::startup_failed(service, class, Some(field));
            ExitCode::FAILURE
        }
    }
}

fn config_path(mut args: impl Iterator<Item = OsString>) -> Option<PathBuf> {
    let flag = args.next()?;
    let path = args.next()?;
    (flag == "--config" && !path.is_empty() && path != "--config" && args.next().is_none())
        .then(|| path.into())
}

fn start<P>(
    service: &'static str,
    settings: config::Config<P>,
    router: impl FnOnce(P) -> Router,
) -> Result<Result<(), ServerError>, StartupFailure> {
    let transport = transport(settings.transport)?;
    let config::Config {
        server,
        shutdown,
        product,
        ..
    } = settings;
    let limits = Limits {
        max_connections: server.max_connections.get(),
        max_in_flight: server.max_in_flight.get(),
        max_body_bytes: server.max_body_bytes.get(),
        header_timeout: server.header_timeout,
        request_timeout: server.request_timeout,
        write_timeout: server.write_timeout,
        idle_timeout: server.idle_timeout,
        withdraw: shutdown.withdraw,
        drain: shutdown.drain,
    };
    let runtime = Runtime::new().map_err(|_| StartupFailure("init_failed", "runtime"))?;
    let telemetry = match settings.otlp {
        None => telemetry::Telemetry::local(service),
        #[cfg(not(feature = "otlp"))]
        Some(_) => return Err(StartupFailure("unsupported_feature", "telemetry.otlp")),
        #[cfg(feature = "otlp")]
        Some(otlp) => {
            use telemetry::ExportError;
            let ca = config::read_file(&otlp.ca_file, 64 * 1024)
                .map_err(|e| StartupFailure(e.class, "telemetry.otlp.ca_file"))?;
            telemetry::Telemetry::otlp(
                service,
                &otlp.endpoint,
                &ca,
                otlp.export_timeout,
                runtime.handle(),
            )
            .map_err(|error| match error {
                ExportError::Endpoint => {
                    StartupFailure("invalid_config", "telemetry.otlp.endpoint")
                }
                ExportError::Trust => StartupFailure("invalid_trust", "telemetry.otlp.ca_file"),
                ExportError::Client => StartupFailure("init_failed", "telemetry.otlp"),
            })?
        }
    };
    let mut deadline = None;
    let outcome = runtime.block_on(async {
        let server_app = Server::new(router(product), transport, limits, |app| {
            telemetry.observe(app, |response| {
                response
                    .extensions()
                    .get::<web::AdmissionRejected>()
                    .is_some()
            })
        })
        .map_err(|_| StartupFailure("invalid_config", "server"))?;
        let mut term = signal(SignalKind::terminate())
            .map_err(|_| StartupFailure("init_failed", "SIGTERM"))?;
        let mut interrupt =
            signal(SignalKind::interrupt()).map_err(|_| StartupFailure("init_failed", "SIGINT"))?;
        let listener = TcpListener::bind(server.listen)
            .await
            .map_err(|_| StartupFailure("bind_failed", "server.listen"))?;
        let address = listener
            .local_addr()
            .map_err(|_| StartupFailure("address_failed", "server.listen"))?;
        telemetry::started(service, address.port());
        let stop = async {
            tokio::select! {
                _ = term.recv() => {}
                _ = interrupt.recv() => {}
            }
            let now = Instant::now();
            deadline = Some(now + shutdown.withdraw + shutdown.drain + shutdown.cleanup);
            now
        };
        Ok(server_app.serve(listener, stop).await)
    });
    let cleanup = Instant::now() + shutdown.cleanup;
    let end = deadline.map_or(cleanup, |end| end.min(cleanup));
    #[cfg(feature = "otlp")]
    runtime.block_on(telemetry.shutdown(end));
    runtime.shutdown_timeout(end.saturating_duration_since(Instant::now()));
    outcome
}

fn transport(profile: config::Transport) -> Result<Transport, StartupFailure> {
    match profile {
        config::Transport::Loopback {} => Ok(Transport::Loopback),
        #[cfg(not(feature = "tls"))]
        config::Transport::Tls { .. } => {
            Err(StartupFailure("unsupported_feature", "transport.mode"))
        }
        #[cfg(feature = "tls")]
        config::Transport::Tls {
            certificate_file,
            private_key_file,
            handshake_timeout,
        } => {
            let chain = config::read_file(&certificate_file, 64 * 1024)
                .map_err(|e| StartupFailure(e.class, "transport.certificate_file"))?;
            let key = config::read_file(&private_key_file, 64 * 1024)
                .map_err(|e| StartupFailure(e.class, "transport.private_key_file"))?;
            let config = tls::server_config(&chain, &key)
                .map_err(|_| StartupFailure("invalid_identity", "transport"))?;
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
