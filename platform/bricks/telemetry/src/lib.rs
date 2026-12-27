use std::io::ErrorKind;

use opentelemetry_sdk::{
    Resource,
    trace::{Sampler, SdkTracerProvider},
};
use tracing::{error, info};

#[cfg(feature = "otlp")]
mod export;
#[cfg(feature = "otlp")]
pub use export::ExportError;
mod http;
mod stderr;
pub use stderr::{Diagnostics, install, subscriber};

const TELEMETRY_TARGET: &str = "telemetry";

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
    DrainTimeoutAfterListenerFailure(ErrorKind),
    ListenerFailed(ErrorKind),
    InvalidServer,
}

pub fn stopped(service: &'static str, outcome: StopOutcome) {
    let (outcome, io_error_kind) = match outcome {
        StopOutcome::Drained => ("drained", None),
        StopOutcome::DrainTimeout => ("drain_timeout", None),
        StopOutcome::DrainTimeoutAfterListenerFailure(kind) => ("drain_timeout", Some(kind)),
        StopOutcome::ListenerFailed(kind) => ("accept_failed", Some(kind)),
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
    traces: SdkTracerProvider,
    #[cfg(feature = "otlp")]
    export: Option<export::OtlpState>,
}

impl Telemetry {
    pub fn local(service: &'static str) -> Self {
        let traces = SdkTracerProvider::builder()
            .with_resource(service_resource(service))
            .with_sampler(Sampler::AlwaysOff)
            .build();
        Self {
            service,
            traces,
            #[cfg(feature = "otlp")]
            export: None,
        }
    }
}

fn service_resource(service: &'static str) -> Resource {
    Resource::builder_empty().with_service_name(service).build()
}
