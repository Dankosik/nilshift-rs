use std::io::ErrorKind;

#[cfg(feature = "otlp")]
use opentelemetry_sdk::metrics::SdkMeterProvider;
use opentelemetry_sdk::{
    Resource,
    trace::{Sampler, SdkTracerProvider},
};
use tracing::{Subscriber, error, info};
use tracing_subscriber::{filter::filter_fn, fmt, layer::SubscriberExt};

#[cfg(feature = "otlp")]
mod export;
#[cfg(feature = "otlp")]
pub use export::ExportError;
mod http;
mod stderr;
pub use stderr::{Diagnostics, install};

const TELEMETRY_TARGET: &str = "telemetry";

pub fn subscriber(
    writer: impl for<'a> fmt::MakeWriter<'a> + Send + Sync + 'static,
) -> impl Subscriber + Send + Sync {
    tracing_subscriber::registry()
        .with(filter_fn(|metadata| {
            matches!(metadata.target(), TELEMETRY_TARGET | "service")
        }))
        .with(
            fmt::layer()
                .json()
                .with_current_span(false)
                .with_writer(writer)
                .log_internal_errors(false),
        )
}

pub fn startup_failed(service: &'static str, class: &'static str, field: Option<&'static str>) {
    error!(target: TELEMETRY_TARGET, service, class, field, event = "startup_failed");
}

pub fn started(service: &'static str, port: u16) {
    info!(target: TELEMETRY_TARGET, service, port, event = "started");
}

pub fn panicked(service: &'static str) {
    error!(target: TELEMETRY_TARGET, service, event = "panic");
}

pub enum StopOutcome {
    Drained,
    DrainTimeout,
    AcceptFailed(ErrorKind),
    InvalidServer,
}

pub fn stopped(service: &'static str, outcome: StopOutcome) {
    let (outcome, io_error_kind) = match outcome {
        StopOutcome::Drained => ("drained", None),
        StopOutcome::DrainTimeout => ("drain_timeout", None),
        StopOutcome::AcceptFailed(kind) => ("accept_failed", Some(kind)),
        StopOutcome::InvalidServer => ("invalid_server", None),
    };
    info!(
        target: TELEMETRY_TARGET,
        service,
        outcome,
        io_error_kind = io_error_kind.map(tracing::field::debug),
        event = "stopped",
    );
}

pub struct Telemetry {
    service: &'static str,
    providers: Providers,
}

enum Providers {
    Local(SdkTracerProvider),
    #[cfg(feature = "otlp")]
    Otlp {
        traces: SdkTracerProvider,
        metrics: SdkMeterProvider,
    },
}

impl Telemetry {
    pub fn local(service: &'static str) -> Self {
        let traces = SdkTracerProvider::builder()
            .with_resource(service_resource(service))
            .with_sampler(Sampler::AlwaysOff)
            .build();
        Self {
            service,
            providers: Providers::Local(traces),
        }
    }
}

fn service_resource(service: &'static str) -> Resource {
    Resource::builder_empty().with_service_name(service).build()
}
