use std::time::Duration;

use axum::http::header;
use opentelemetry_http::{Bytes, HttpClient, HttpError, Request, Response};
use opentelemetry_otlp::{
    MetricExporter, Protocol, RetryPolicy, SpanExporter, WithExportConfig, WithHttpConfig,
};
use opentelemetry_sdk::{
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

use crate::{Providers, TELEMETRY_TARGET, Telemetry, service_resource};

const OTLP_PROTOCOL: Protocol = Protocol::HttpJson;
const OTLP_CONTENT_TYPE: &str = "application/json";

#[derive(Debug)]
pub enum ExportError {
    Endpoint,
    Trust,
    Initialization,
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
        let client = CollectorClient::build(ca, timeout, runtime)?;
        let span_exporter = configure_http_exporter(
            SpanExporter::builder().with_http(),
            format!("{origin}/v1/traces"),
            client.clone(),
            timeout,
        )
        .build()
        .map_err(|_| ExportError::Initialization)?;
        let metric_exporter = configure_http_exporter(
            MetricExporter::builder().with_http(),
            format!("{origin}/v1/metrics"),
            client,
            timeout,
        )
        .with_temporality(Temporality::Cumulative)
        .build()
        .map_err(|_| ExportError::Initialization)?;

        let resource = service_resource(service);
        let batch = BatchConfigBuilder::default()
            .with_max_queue_size(256)
            .with_max_export_batch_size(64)
            .with_scheduled_delay(Duration::from_secs(1))
            .build();
        let traces = SdkTracerProvider::builder()
            .with_resource(resource.clone())
            .with_sampler(Sampler::AlwaysOn)
            .with_span_limits(SpanLimits::default())
            .with_span_processor(BatchSpanProcessor::new(span_exporter, batch))
            .build();
        let reader = PeriodicReader::builder(metric_exporter)
            .with_interval(Duration::from_secs(10))
            .build();
        let metrics = SdkMeterProvider::builder()
            .with_resource(resource)
            .with_reader(reader)
            .build();
        Ok(Self {
            service,
            providers: Providers::Otlp { traces, metrics },
        })
    }

    pub async fn shutdown(self, deadline: Instant) {
        let Self { service, providers } = self;
        let (traces, metrics) = match providers {
            Providers::Local(_) => return,
            Providers::Otlp { traces, metrics } => (traces, metrics),
        };
        let traces_shutdown = spawn_blocking(move || {
            traces.shutdown_with_timeout(deadline.saturating_duration_since(Instant::now()))
        });
        let metrics_shutdown = spawn_blocking(move || metrics.shutdown());
        let shutdown = async { tokio::join!(traces_shutdown, metrics_shutdown) };
        let reason = match timeout_at(deadline, shutdown).await {
            Err(_) => "deadline",
            Ok((ref traces, ref metrics)) => {
                let traces_ok = matches!(traces, Ok(Ok(())));
                let metrics_ok = matches!(metrics, Ok(Ok(())));
                match (traces_ok, metrics_ok) {
                    (true, true) => return,
                    (true, false) => "metrics_failed",
                    (false, true) => "traces_failed",
                    (false, false) => "both_failed",
                }
            }
        };
        tracing::warn!(target: TELEMETRY_TARGET, service, event = "export_shutdown_incomplete", reason);
    }
}

fn configure_http_exporter<B: WithExportConfig + WithHttpConfig>(
    builder: B,
    endpoint: String,
    client: CollectorClient,
    timeout: Duration,
) -> B {
    builder
        .with_protocol(OTLP_PROTOCOL)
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
    if url.port() == Some(0) {
        return Err(ExportError::Endpoint);
    }
    Ok(url.origin().ascii_serialization())
}

fn collector_roots(ca: &[u8]) -> Result<RootCertStore, ExportError> {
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
    Ok(roots)
}

fn collector_tls_config(ca: &[u8]) -> Result<ClientConfig, ExportError> {
    let roots = collector_roots(ca)?;
    Ok(
        ClientConfig::builder_with_provider(aws_lc_rs::default_provider().into())
            .with_protocol_versions(&[&TLS13])
            .map_err(|_| ExportError::Initialization)?
            .with_root_certificates(roots)
            .with_no_client_auth(),
    )
}

#[derive(Clone, Debug)]
struct CollectorClient {
    runtime: Handle,
    client: Client,
}

impl CollectorClient {
    fn build(ca: &[u8], timeout: Duration, runtime: &Handle) -> Result<Self, ExportError> {
        Ok(Self {
            runtime: runtime.clone(),
            client: Client::builder()
                .https_only(true)
                .tls_backend_preconfigured(collector_tls_config(ca)?)
                .redirect(redirect::Policy::none())
                .no_proxy()
                .timeout(timeout)
                .build()
                .map_err(|_| ExportError::Initialization)?,
        })
    }
}

#[async_trait::async_trait]
impl HttpClient for CollectorClient {
    async fn send_bytes(&self, mut request: Request<Bytes>) -> Result<Response<Bytes>, HttpError> {
        request.headers_mut().clear();
        request.headers_mut().insert(
            header::CONTENT_TYPE,
            header::HeaderValue::from_static(OTLP_CONTENT_TYPE),
        );
        let client = self.client.clone();
        self.runtime
            .spawn(async move { client.send_bytes(request).await })
            .await?
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn collector_origin_requires_a_host_and_a_usable_port() {
        for endpoint in ["https://", "https://:4318", "https://example.test:0"] {
            assert!(matches!(
                collector_origin(endpoint),
                Err(ExportError::Endpoint)
            ));
        }
        assert_eq!(
            collector_origin("https://EXAMPLE.test:443/").unwrap(),
            "https://example.test",
        );
        assert_eq!(
            collector_origin("https://[::1]:4318").unwrap(),
            "https://[::1]:4318",
        );
    }
}
