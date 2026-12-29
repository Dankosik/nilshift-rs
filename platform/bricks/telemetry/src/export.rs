use std::{
    sync::{Arc, OnceLock},
    time::Duration,
};

use axum::http::{StatusCode, header};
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
    pki_types::{CertificateDer, ServerName, pem::PemObject},
    version::TLS13,
};
use tokio::{
    runtime::Handle,
    task::spawn_blocking,
    time::{Instant, timeout_at},
};
use x509_parser::parse_x509_certificate;

use crate::{TELEMETRY_TARGET, Telemetry, service_resource};

const OTLP_PROTOCOL: Protocol = Protocol::HttpJson;
const OTLP_CONTENT_TYPE: &str = "application/json";
const TRACES_PATH: &str = "/v1/traces";
const METRICS_PATH: &str = "/v1/metrics";

#[derive(Debug)]
pub enum ExportError {
    Endpoint,
    Trust,
    Initialization,
}

pub(super) struct OtlpState {
    pub(super) metrics: SdkMeterProvider,
    cutoff: Arc<OnceLock<Instant>>,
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
        let cutoff = Arc::new(OnceLock::new());
        let client = CollectorClient::build(service, ca, timeout, runtime, Arc::clone(&cutoff))?;
        let span_exporter = configure_http_exporter(
            SpanExporter::builder().with_http(),
            format!("{origin}{TRACES_PATH}"),
            client.clone(),
            timeout,
        )
        .build()
        .map_err(|_| ExportError::Initialization)?;
        let metric_exporter = configure_http_exporter(
            MetricExporter::builder().with_http(),
            format!("{origin}{METRICS_PATH}"),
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
            traces,
            export: Some(OtlpState { metrics, cutoff }),
        })
    }

    pub async fn shutdown(self, deadline: Instant) {
        let Self {
            service,
            traces,
            export: Some(OtlpState { metrics, cutoff }),
        } = self
        else {
            return;
        };
        cutoff.get_or_init(|| deadline);
        let traces_shutdown = spawn_blocking(move || {
            traces.shutdown_with_timeout(deadline.saturating_duration_since(Instant::now()))
        });
        let metrics_shutdown = spawn_blocking(move || metrics.shutdown());
        let shutdown = async { tokio::join!(traces_shutdown, metrics_shutdown) };
        let reason = match timeout_at(deadline, shutdown).await {
            Err(_) => "deadline",
            Ok(_) if Instant::now() >= deadline => "deadline",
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
    let endpoint = endpoint.trim_suffix('/');
    let (scheme, authority) = endpoint.split_once("://").ok_or(ExportError::Endpoint)?;
    if !scheme.eq_ignore_ascii_case("https")
        || authority.contains(['@', '/', '\\', '?', '#'])
        || authority.contains(|c: char| c.is_whitespace() || c.is_control())
    {
        return Err(ExportError::Endpoint);
    }
    let url = Url::parse(endpoint).map_err(|_| ExportError::Endpoint)?;
    if let Some(domain) = url.domain() {
        ServerName::try_from(domain).map_err(|_| ExportError::Endpoint)?;
    }
    if url.port() == Some(0) {
        return Err(ExportError::Endpoint);
    }
    Ok(url.origin().ascii_serialization())
}

fn collector_roots(ca: &[u8]) -> Result<RootCertStore, ExportError> {
    let pem = str::from_utf8(ca).map_err(|_| ExportError::Trust)?;
    let mut roots = RootCertStore::empty();
    for section in CertificateDer::pem_slice_iter(ca) {
        let der = section.map_err(|_| ExportError::Trust)?;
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
        roots.add(der).map_err(|_| ExportError::Trust)?;
    }
    if roots.is_empty() || roots.len() != pem.matches("-----BEGIN ").count() {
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
    service: &'static str,
    runtime: Handle,
    client: Client,
    deadline: Arc<OnceLock<Instant>>,
}

impl CollectorClient {
    fn build(
        service: &'static str,
        ca: &[u8],
        timeout: Duration,
        runtime: &Handle,
        deadline: Arc<OnceLock<Instant>>,
    ) -> Result<Self, ExportError> {
        Ok(Self {
            service,
            deadline,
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
        let (signal, rejected_count_field) = match request.uri().path() {
            TRACES_PATH => ("traces", "rejectedSpans"),
            METRICS_PATH => ("metrics", "rejectedDataPoints"),
            _ => return Err("unexpected OTLP path".into()),
        };
        let client = self.client.clone();
        let cutoff = self.deadline.clone();
        let result = self
            .runtime
            .spawn(async move {
                let send = client.send_bytes(request);
                match cutoff.get() {
                    None => send.await,
                    Some(&deadline) if Instant::now() >= deadline => return Err("deadline"),
                    Some(&deadline) => timeout_at(deadline, send).await.map_err(|_| "deadline")?,
                }
                .map_err(|_| "transport")
            })
            .await?;
        let reason = match result {
            Err(reason) => reason,
            Ok(response) => match rejection(&response, rejected_count_field) {
                Some(reason) => reason,
                None => return Ok(response),
            },
        };
        tracing::warn!(target: TELEMETRY_TARGET, service = self.service, event = "export_failed", signal, reason);
        Err(reason.into())
    }
}

fn rejection(response: &Response<Bytes>, rejected_count_field: &str) -> Option<&'static str> {
    if !response.status().is_success() {
        return Some("http_status");
    }
    if response.status() != StatusCode::OK {
        return Some("invalid_response");
    }
    let Ok(serde_json::Value::Object(body)) = serde_json::from_slice(response.body()) else {
        return Some("invalid_response");
    };
    let partial = body
        .get("partialSuccess")
        .filter(|value| !value.is_null())?;
    let Some(fields) = partial.as_object() else {
        return Some("invalid_response");
    };
    let count = fields
        .get(rejected_count_field)
        .filter(|value| !value.is_null())?;
    match count.as_u64().or_else(|| count.as_str()?.parse().ok()) {
        Some(0) => None,
        Some(_) => Some("partial_success"),
        None => Some("invalid_response"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn expired_shutdown_prevents_new_collector_connections_while_runtime_stays_alive() {
        use axum::{Router, body::Body, routing::get};
        use rcgen::{BasicConstraints, CertificateParams, IsCa, KeyPair};
        use tower::ServiceExt;

        let mut ca = CertificateParams::default();
        ca.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
        let pem = ca.self_signed(&KeyPair::generate().unwrap()).unwrap().pem();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("https://{}", listener.local_addr().unwrap());
        let telemetry = Telemetry::otlp(
            "test",
            &origin,
            pem.as_bytes(),
            Duration::from_secs(1),
            &Handle::current(),
        )
        .unwrap();
        let app = telemetry.observe(Router::new().route("/", get(|| async { "ok" })), |_| false);
        let response = app
            .oneshot(Request::get("/").body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        telemetry.shutdown(Instant::now()).await;
        assert!(
            tokio::time::timeout(Duration::from_millis(500), listener.accept())
                .await
                .is_err()
        );
    }

    #[tokio::test]
    async fn expired_cleanup_is_distinct_from_a_transport_failure() {
        let tls = ClientConfig::builder_with_provider(aws_lc_rs::default_provider().into())
            .with_protocol_versions(&[&TLS13])
            .unwrap()
            .with_root_certificates(RootCertStore::empty())
            .with_no_client_auth();
        let client = CollectorClient {
            service: "test",
            runtime: Handle::current(),
            client: Client::builder()
                .tls_backend_preconfigured(tls)
                .no_proxy()
                .timeout(Duration::from_secs(3))
                .build()
                .unwrap(),
            deadline: Arc::default(),
        };
        let invalid = Request::post("/v1/traces").body(Bytes::new()).unwrap();
        let error = client.send_bytes(invalid).await.unwrap_err();
        assert_eq!(error.to_string(), "transport");

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("https://{}/v1/traces", listener.local_addr().unwrap());
        let request = || Request::post(&url).body(Bytes::new()).unwrap();
        let deadline = Instant::now() + Duration::from_millis(500);
        client.deadline.set(deadline).unwrap();
        let (accepted, result) = tokio::join!(
            timeout_at(deadline, listener.accept()),
            client.send_bytes(request()),
        );
        let _connection = accepted.unwrap().unwrap();
        assert_eq!(result.unwrap_err().to_string(), "deadline");
        let error = client.send_bytes(request()).await.unwrap_err();
        assert_eq!(error.to_string(), "deadline");
    }

    #[test]
    fn collector_origin_requires_a_host_and_a_usable_port() {
        for endpoint in ["https://", "https://:4318", "https://example.test:0"] {
            std::assert_matches!(collector_origin(endpoint), Err(ExportError::Endpoint));
        }
        assert_eq!(
            collector_origin("HTTPS://EXAMPLE.test:443/").unwrap(),
            "https://example.test",
        );
        assert_eq!(
            collector_origin("https://example.test:").unwrap(),
            "https://example.test"
        );
        assert_eq!(
            collector_origin("https://[::1]:4318").unwrap(),
            "https://[::1]:4318",
        );
    }
}
