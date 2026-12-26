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

pub fn stopped(service: &'static str, outcome: &'static str) {
    info!(target: TELEMETRY_TARGET, service, outcome, event = "stopped");
}

pub struct Telemetry {
    service: &'static str,
    traces: SdkTracerProvider,
    #[cfg(feature = "otlp")]
    metrics: Option<opentelemetry_sdk::metrics::SdkMeterProvider>,
}

impl Telemetry {
    pub fn local(service: &'static str) -> Self {
        let traces = SdkTracerProvider::builder()
            .with_resource(Resource::builder_empty().with_service_name(service).build())
            .with_sampler(Sampler::AlwaysOff)
            .build();
        Self {
            service,
            traces,
            #[cfg(feature = "otlp")]
            metrics: None,
        }
    }
}
