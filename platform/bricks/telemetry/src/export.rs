use std::time::Duration;

use axum::http::{StatusCode, header};
use opentelemetry::{
    Context, KeyValue,
    metrics::{Counter, Histogram, MeterProvider},
    trace::{Status, TraceContextExt},
};
use opentelemetry_http::{Bytes, HttpClient, HttpError, Request, Response};
use opentelemetry_otlp::{
    MetricExporter, Protocol, RetryPolicy, SpanExporter, WithExportConfig, WithHttpConfig,
};
use opentelemetry_sdk::{
    Resource,
    metrics::{PeriodicReader, SdkMeterProvider, Temporality},
    trace::{BatchConfigBuilder, BatchSpanProcessor, Sampler, SdkTracerProvider, SpanLimits},
};
use reqwest::{Client, Url, redirect};
use rustls::{
    ClientConfig, RootCertStore,
    crypto::aws_lc_rs,
    pki_types::{
        CertificateDer,
        pem::{PemObject, SectionKind},
    },
    version::TLS13,
};
use tokio::{
    runtime::Handle,
    task::spawn_blocking,
    time::{Instant, timeout_at},
};
use x509_parser::parse_x509_certificate;

use crate::Telemetry;

#[derive(Debug)]
pub enum ExportError {
    Endpoint,
    Trust,
    Client,
}

impl Telemetry {
    pub fn otlp(
        service: &'static str,
        endpoint: &str,
        ca: &[u8],
        timeout: Duration,
        runtime: &Handle,
    ) -> Result<Self, ExportError> {
        let origin = collector_origin(endpoint)?;
        let client = Collector {
            runtime: runtime.clone(),
            client: Client::builder()
                .https_only(true)
                .tls_backend_preconfigured(trust(ca)?)
                .redirect(redirect::Policy::none())
                .no_proxy()
                .timeout(timeout)
                .build()
                .map_err(|_| ExportError::Client)?,
        };
        let spans = configure_http_exporter(
            SpanExporter::builder().with_http(),
            format!("{origin}/v1/traces"),
            client.clone(),
            timeout,
        )
        .build()
        .map_err(|_| ExportError::Client)?;
        let measurements = configure_http_exporter(
            MetricExporter::builder().with_http(),
            format!("{origin}/v1/metrics"),
            client,
            timeout,
        )
        .with_temporality(Temporality::Cumulative)
        .build()
        .map_err(|_| ExportError::Client)?;

        let resource = Resource::builder_empty().with_service_name(service).build();
        let batch = BatchConfigBuilder::default()
            .with_max_queue_size(256)
            .with_max_export_batch_size(64)
            .with_scheduled_delay(Duration::from_secs(1))
            .build();
        let traces = SdkTracerProvider::builder()
            .with_resource(resource.clone())
            .with_sampler(Sampler::AlwaysOn)
            .with_span_limits(SpanLimits::default())
            .with_span_processor(BatchSpanProcessor::new(spans, batch))
            .build();
        let reader = PeriodicReader::builder(measurements)
            .with_interval(Duration::from_secs(10))
            .build();
        let metrics = SdkMeterProvider::builder()
            .with_resource(resource)
            .with_reader(reader)
            .build();
        Ok(Self {
            service,
            traces,
            metrics: Some(metrics),
        })
    }

    pub async fn shutdown(self, deadline: Instant) {
        let Some(metrics) = self.metrics else { return };
        let traces = spawn_blocking(move || {
            self.traces
                .shutdown_with_timeout(deadline.saturating_duration_since(Instant::now()))
        });
        let metrics = spawn_blocking(move || metrics.shutdown());
        let reason = match timeout_at(deadline, async { tokio::join!(traces, metrics) }).await {
            Ok((Ok(Ok(())), Ok(Ok(())))) => return,
            Ok((Ok(Ok(())), _)) => "metrics_failed",
            Ok((_, Ok(Ok(())))) => "traces_failed",
            Ok((_, _)) => "both_failed",
            Err(_) => "deadline",
        };
        tracing::warn!(target: "telemetry", service = self.service, event = "export_shutdown_incomplete", reason);
    }
}

fn configure_http_exporter<B: WithExportConfig + WithHttpConfig>(
    builder: B,
    endpoint: String,
    client: Collector,
    timeout: Duration,
) -> B {
    builder
        .with_protocol(Protocol::HttpJson)
        .with_endpoint(endpoint)
        .with_http_client(client)
        .with_timeout(timeout)
        .with_retry_policy(RetryPolicy::disabled())
}

fn collector_origin(endpoint: &str) -> Result<String, ExportError> {
    let endpoint = endpoint.strip_suffix('/').unwrap_or(endpoint);
    let authority = endpoint
        .strip_prefix("https://")
        .ok_or(ExportError::Endpoint)?;
    if authority.contains(['@', '/', '\\', '?', '#'])
        || authority.ends_with(':')
        || authority.contains(|c: char| c.is_whitespace() || c.is_control())
    {
        return Err(ExportError::Endpoint);
    }
    let url = Url::parse(endpoint).map_err(|_| ExportError::Endpoint)?;
    if !url.has_host() || url.port() == Some(0) {
        return Err(ExportError::Endpoint);
    }
    Ok(url.origin().ascii_serialization())
}

fn trust(ca: &[u8]) -> Result<ClientConfig, ExportError> {
    let mut roots = RootCertStore::empty();
    for section in <(SectionKind, Vec<u8>)>::pem_slice_iter(ca) {
        let Ok((SectionKind::Certificate, der)) = section else {
            return Err(ExportError::Trust);
        };
        let Ok(([], cert)) = parse_x509_certificate(&der) else {
            return Err(ExportError::Trust);
        };
        if !cert.validity().is_valid()
            || !cert.is_ca()
            || cert
                .key_usage()
                .map_err(|_| ExportError::Trust)?
                .is_some_and(|usage| !usage.value.key_cert_sign())
        {
            return Err(ExportError::Trust);
        }
        roots
            .add(CertificateDer::from(der))
            .map_err(|_| ExportError::Trust)?;
    }
    if roots.is_empty() {
        return Err(ExportError::Trust);
    }
    Ok(
        ClientConfig::builder_with_provider(aws_lc_rs::default_provider().into())
            .with_protocol_versions(&[&TLS13])
            .map_err(|_| ExportError::Client)?
            .with_root_certificates(roots)
            .with_no_client_auth(),
    )
}

#[derive(Clone, Debug)]
struct Collector {
    runtime: Handle,
    client: Client,
}

#[async_trait::async_trait]
impl HttpClient for Collector {
    async fn send_bytes(&self, mut request: Request<Bytes>) -> Result<Response<Bytes>, HttpError> {
        request.headers_mut().clear();
        request.headers_mut().insert(
            header::CONTENT_TYPE,
            header::HeaderValue::from_static("application/json"),
        );
        let client = self.client.clone();
        self.runtime
            .spawn(async move { client.send_bytes(request).await })
            .await?
    }
}

#[derive(Clone)]
pub(super) struct HttpResponseTelemetry {
    duration: Histogram<f64>,
    failures: Counter<u64>,
}

impl HttpResponseTelemetry {
    pub(super) fn new(provider: &SdkMeterProvider) -> Self {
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

    pub(super) fn record_response(
        &self,
        method: &str,
        route: Option<&str>,
        status: StatusCode,
        outcome: &'static str,
        elapsed: Duration,
    ) {
        let mut attributes = vec![
            KeyValue::new("http.request.method", method.to_owned()),
            KeyValue::new("http.response.status_code", i64::from(status.as_u16())),
            KeyValue::new("outcome", outcome),
        ];
        if let Some(route) = route {
            attributes.push(KeyValue::new("http.route", route.to_owned()));
        }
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
