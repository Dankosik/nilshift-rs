use std::time::Instant;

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
    propagation::{Extractor, TextMapPropagator},
    trace::{Span, SpanKind, TraceContextExt, Tracer, TracerProvider},
};
use opentelemetry_sdk::propagation::TraceContextPropagator;
use tracing::{Instrument, info, info_span};

#[cfg(feature = "otlp")]
use {
    axum::http::StatusCode,
    opentelemetry::{
        KeyValue,
        metrics::{Counter, Histogram, MeterProvider},
        trace::Status,
    },
    opentelemetry_sdk::metrics::SdkMeterProvider,
    std::time::Duration,
};

use crate::{Providers, TELEMETRY_TARGET, Telemetry};

#[derive(Clone, Copy)]
enum ResponseOutcome {
    AdmissionRejected,
    Responded,
}

impl ResponseOutcome {
    fn as_str(self) -> &'static str {
        match self {
            Self::AdmissionRejected => "admission_rejected",
            Self::Responded => "responded",
        }
    }
}

impl Telemetry {
    pub fn observe(&self, app: Router, is_admission_rejected: fn(&Response) -> bool) -> Router {
        let service = self.service;
        #[cfg(not(feature = "otlp"))]
        let Providers::Local(traces) = &self.providers;
        #[cfg(feature = "otlp")]
        let (traces, metrics) = match &self.providers {
            Providers::Local(traces) => (traces, None),
            Providers::Otlp {
                traces, metrics, ..
            } => (traces, Some(metrics)),
        };
        let tracer = traces.tracer("telemetry");
        #[cfg(feature = "otlp")]
        let response_telemetry = metrics.map(HttpResponseTelemetry::new);

        app.layer(middleware::from_fn(move |request: Request, next: Next| {
            let start = Instant::now();
            let route = request.extensions().get::<MatchedPath>();
            let method = method_label(request.method());
            let parent = parent_context(request.headers());
            let span = tracer
                .span_builder("http.request")
                .with_kind(SpanKind::Server)
                .start_with_context(&tracer, &parent);
            let request_span = info_span!(
                target: TELEMETRY_TARGET,
                parent: None,
                "http.request",
                service,
                method,
                route = route.map(MatchedPath::as_str),
                trace_id = %span.span_context().trace_id(),
                span_id = %span.span_context().span_id(),
            );
            #[cfg(feature = "otlp")]
            let recording = response_telemetry
                .as_ref()
                .map(|metrics| (metrics.clone(), route.cloned()));
            async move {
                let response = next.run(request).await;
                let outcome = if is_admission_rejected(&response) {
                    ResponseOutcome::AdmissionRejected
                } else {
                    ResponseOutcome::Responded
                };
                let elapsed = start.elapsed();
                #[cfg(feature = "otlp")]
                if let Some((telemetry, route)) = recording {
                    telemetry.record_response(
                        method,
                        route.as_ref().map(MatchedPath::as_str),
                        response.status(),
                        outcome,
                        elapsed,
                    );
                }
                info!(
                    target: TELEMETRY_TARGET,
                    event = "response",
                    outcome = outcome.as_str(),
                    status = response.status().as_u16(),
                    duration_ms = elapsed.as_secs_f64() * 1000.0,
                );
                response
            }
            .instrument(request_span)
            .with_context(Context::new().with_span(span))
        }))
    }
}

fn method_label(method: &Method) -> &'static str {
    match *method {
        Method::GET => "GET",
        Method::POST => "POST",
        Method::HEAD => "HEAD",
        Method::OPTIONS => "OPTIONS",
        Method::PUT => "PUT",
        Method::PATCH => "PATCH",
        Method::DELETE => "DELETE",
        Method::CONNECT => "CONNECT",
        Method::TRACE => "TRACE",
        Method::QUERY => "QUERY",
        _ => "_OTHER",
    }
}

const TRACEPARENT: &str = "traceparent";

struct TraceParent<'a>(&'a str);

impl Extractor for TraceParent<'_> {
    fn get(&self, key: &str) -> Option<&str> {
        key.eq_ignore_ascii_case(TRACEPARENT).then_some(self.0)
    }

    fn keys(&self) -> Vec<&str> {
        vec![TRACEPARENT]
    }
}

fn parent_context(headers: &HeaderMap) -> Context {
    let base = Context::new();
    let Some(value) = traceparent(headers) else {
        return base;
    };
    TraceContextPropagator::new().extract_with_context(&base, &TraceParent(value))
}

fn traceparent(headers: &HeaderMap) -> Option<&str> {
    let mut values = headers.get_all(TRACEPARENT).iter();
    let value = values.next()?.to_str().ok()?.trim();
    if values.next().is_some() {
        return None;
    }

    let mut parts = value.splitn(5, '-');
    for width in [2, 32, 16, 2] {
        let part = parts.next()?;
        if part.len() != width || part.bytes().any(|b| b.is_ascii_uppercase() || b == b'+') {
            return None;
        }
    }
    let Some(extension) = parts.next() else {
        return Some(value);
    };
    if value.starts_with("00-") {
        return None;
    }
    let prefix_with_separator = value.len() - extension.len();
    value.get(..prefix_with_separator)
}

#[cfg(feature = "otlp")]
#[derive(Clone)]
struct HttpResponseTelemetry {
    duration: Histogram<f64>,
    failures: Counter<u64>,
}

#[cfg(feature = "otlp")]
impl HttpResponseTelemetry {
    fn new(provider: &SdkMeterProvider) -> Self {
        let meter = provider.meter("telemetry");
        Self {
            duration: meter
                .f64_histogram("http.server.request.duration")
                .with_unit("s")
                .with_boundaries(vec![
                    0.005, 0.01, 0.025, 0.05, 0.075, 0.1, 0.25, 0.5, 0.75, 1.0, 2.5, 5.0, 7.5, 10.0,
                ])
                .build(),
            failures: meter.u64_counter("http.server.request.failures").build(),
        }
    }

    fn record_response(
        &self,
        method: &'static str,
        route: Option<&str>,
        status: StatusCode,
        outcome: ResponseOutcome,
        elapsed: Duration,
    ) {
        let method = KeyValue::new("http.request.method", method);
        let code = KeyValue::new("http.response.status_code", i64::from(status.as_u16()));
        let outcome = KeyValue::new("outcome", outcome.as_str());
        match route {
            Some(route) => {
                let route = KeyValue::new("http.route", route.to_owned());
                self.record(status, elapsed, [method, code, outcome, route]);
            }
            None => self.record(status, elapsed, [method, code, outcome]),
        }
    }

    fn record<const N: usize>(
        &self,
        status: StatusCode,
        elapsed: Duration,
        attributes: [KeyValue; N],
    ) {
        self.duration.record(elapsed.as_secs_f64(), &attributes);
        if status.is_client_error() || status.is_server_error() {
            self.failures.add(1, &attributes);
        }
        let context = Context::current();
        let span = context.span();
        span.set_attributes(attributes);
        if status.is_server_error() {
            span.set_status(Status::error(status.as_str().to_owned()));
        }
    }
}
