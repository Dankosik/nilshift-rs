use std::{collections::HashMap, io, time::Instant};

use axum::{
    Router,
    extract::{MatchedPath, Request},
    http::{HeaderMap, Method},
    middleware::{self, Next},
    response::Response,
};
use opentelemetry::{
    Context,
    context::FutureExt,
    propagation::TextMapPropagator,
    trace::{Span, SpanKind, TraceContextExt, Tracer, TracerProvider},
};
use opentelemetry_sdk::{
    Resource,
    propagation::TraceContextPropagator,
    trace::{Sampler, SdkTracerProvider},
};
use tracing::{Instrument, Subscriber, error, info, info_span, subscriber::SetGlobalDefaultError};
use tracing_subscriber::{filter::filter_fn, fmt, layer::SubscriberExt};

#[cfg(feature = "otlp")]
mod export;
#[cfg(feature = "otlp")]
pub use export::ExportError;

pub fn subscriber(
    writer: impl for<'a> fmt::MakeWriter<'a> + Send + Sync + 'static,
) -> impl Subscriber + Send + Sync {
    tracing_subscriber::registry()
        .with(filter_fn(|metadata| {
            matches!(metadata.target(), "telemetry" | "service")
        }))
        .with(
            fmt::layer()
                .json()
                .with_current_span(false)
                .with_writer(writer)
                .log_internal_errors(false),
        )
}

pub fn install() -> Result<(), SetGlobalDefaultError> {
    tracing::subscriber::set_global_default(subscriber(io::stderr))
}

pub fn startup_failed(service: &'static str, class: &'static str, field: Option<&'static str>) {
    error!(service, class, field, event = "startup_failed");
}

pub fn started(service: &'static str, port: u16) {
    info!(service, port, event = "started");
}

pub fn panicked(service: &'static str) {
    error!(service, event = "panic");
}

pub fn stopped(service: &'static str, outcome: &'static str) {
    info!(service, outcome, event = "stopped");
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

    pub fn observe(&self, app: Router, rejected: fn(&Response) -> bool) -> Router {
        let service = self.service;
        let tracer = self.traces.tracer("telemetry");
        #[cfg(feature = "otlp")]
        let metrics = self.metrics.as_ref().map(export::HttpMetrics::new);

        app.layer(middleware::from_fn(move |request: Request, next: Next| {
            let start = Instant::now();
            let route = request.extensions().get::<MatchedPath>().cloned();
            let method = request.method().clone();
            #[cfg(feature = "otlp")]
            let metrics = metrics.clone();
            let parent = parent_context(request.headers()).unwrap_or_default();
            let span = tracer
                .span_builder("http.request")
                .with_kind(SpanKind::Server)
                .start_with_context(&tracer, &parent);
            let request_span = info_span!(
                parent: None,
                "http.request",
                service,
                method = method_name(&method),
                route = route.as_ref().map(MatchedPath::as_str),
                trace_id = %span.span_context().trace_id(),
                span_id = %span.span_context().span_id(),
            );
            async move {
                let response = next.run(request).await;
                let outcome = if rejected(&response) {
                    "admission_rejected"
                } else {
                    "responded"
                };
                let duration = start.elapsed().as_secs_f64();
                #[cfg(feature = "otlp")]
                if let Some(metrics) = metrics {
                    metrics.record(
                        method_name(&method),
                        route.as_ref().map(MatchedPath::as_str),
                        response.status(),
                        outcome,
                        duration,
                    );
                }
                info!(
                    event = "response",
                    outcome,
                    status = response.status().as_u16(),
                    duration_ms = duration * 1000.0,
                );
                response
            }
            .instrument(request_span)
            .with_context(Context::new().with_span(span))
        }))
    }
}

fn method_name(method: &Method) -> &str {
    match *method {
        Method::GET
        | Method::POST
        | Method::HEAD
        | Method::OPTIONS
        | Method::PUT
        | Method::PATCH
        | Method::DELETE
        | Method::CONNECT
        | Method::TRACE => method.as_str(),
        _ => "_OTHER",
    }
}

fn parent_context(headers: &HeaderMap) -> Option<Context> {
    let mut values = headers.get_all("traceparent").iter();
    let value = values.next()?.to_str().ok()?.trim();
    if values.next().is_some()
        || !value.split('-').take(4).map(str::len).eq([2, 32, 16, 2])
        || value
            .bytes()
            .take(55)
            .any(|b| b.is_ascii_uppercase() || b == b'+')
        || (value.starts_with("00-") && value.len() != 55)
    {
        return None;
    }
    let carrier = HashMap::from([("traceparent".to_owned(), value.to_owned())]);
    Some(TraceContextPropagator::new().extract_with_context(&Context::new(), &carrier))
}
