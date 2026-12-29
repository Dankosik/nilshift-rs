use std::{
    io::{self, Write},
    sync::{Arc, Mutex},
};

use axum::{
    Router,
    body::Body,
    extract::Request,
    http::{StatusCode, header::HeaderValue},
    response::IntoResponse,
    routing::post,
};
use opentelemetry::{Context, baggage::BaggageExt, trace::TraceContextExt};
use serde_json::Value;
use telemetry::StopOutcome;
use tower::ServiceExt;

#[derive(Clone, Default)]
struct Log(Arc<Mutex<Vec<u8>>>);

impl Write for Log {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        self.0.lock().unwrap().write(data)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Log {
    fn capture(&self) -> tracing::subscriber::DefaultGuard {
        let log = self.clone();
        tracing::subscriber::set_default(telemetry::subscriber(move || log.clone()))
    }

    fn events(&self) -> Vec<Value> {
        let bytes = self.0.lock().unwrap();
        serde_json::Deserializer::from_slice(&bytes)
            .into_iter()
            .collect::<Result<_, _>>()
            .unwrap()
    }
}

#[test]
fn lifecycle_reports_only_selected_process_facts() {
    let log = Log::default();
    let _capture = log.capture();
    let cause = io::Error::other("private-path");
    tracing::error!(target: "dependency", %cause);
    telemetry::startup_failed("example", "invalid_config", Some("server.port"));
    telemetry::started("example", 8080);
    let listener_error = io::Error::new(io::ErrorKind::PermissionDenied, "private-listener");
    telemetry::stopped(
        "example",
        StopOutcome::ListenerFailed(listener_error.kind()),
    );
    let events = log.events();
    assert_eq!(events.len(), 3);
    assert!(events.iter().all(|e| e["fields"]["service"] == "example"));
    assert_eq!(events[0]["level"], "ERROR");
    assert_eq!(events[0]["fields"]["class"], "invalid_config");
    assert_eq!(events[0]["fields"]["field"], "server.port");
    assert_eq!(events[1]["fields"]["port"], 8080);
    assert_eq!(events[2]["level"], "INFO");
    assert_eq!(events[2]["fields"]["event"], "stopped");
    assert_eq!(events[2]["fields"]["outcome"], "accept_failed");
    assert_eq!(events[2]["fields"]["io_error_kind"], "PermissionDenied");
    assert!(!format!("{events:?}").contains("private-"));
}

#[test]
fn stops_without_listener_errors_omit_the_io_category() {
    for (outcome, label) in [
        (StopOutcome::Drained, "drained"),
        (StopOutcome::DrainTimeout, "drain_timeout"),
        (StopOutcome::InvalidServer, "invalid_server"),
    ] {
        let log = Log::default();
        let _capture = log.capture();
        telemetry::stopped("example", outcome);
        let events = log.events();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0]["level"], "INFO");
        let fields = &events[0]["fields"];
        assert_eq!(fields["service"], "example");
        assert_eq!(fields["event"], "stopped");
        assert_eq!(fields["outcome"], label);
        assert!(fields.get("io_error_kind").is_none());
    }
}

const PARENT: &str = "00-4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7-01";

fn request(parent: Option<&str>) -> Request {
    let mut request = Request::post("/v1/items/private-id?private-query")
        .header("authorization", "private-authorization")
        .header("tracestate", "vendor=private-vendor")
        .header("baggage", "key=private-baggage")
        .body(Body::from("private-body"))
        .unwrap();
    if let Some(value) = parent {
        request
            .headers_mut()
            .insert("traceparent", HeaderValue::from_str(value).unwrap());
    }
    request
}

async fn handle(_: String) -> StatusCode {
    tokio::task::yield_now().await;
    let context = Context::current();
    let span = context.span();
    assert!(span.span_context().trace_state().header().is_empty());
    assert!(context.baggage().is_empty());
    let _operation = tracing::info_span!(target: "service", "operation").entered();
    tracing::info!(
        target: "service",
        trace = %span.span_context().trace_id(),
        span = %span.span_context().span_id(),
        event = "handled"
    );
    StatusCode::SERVICE_UNAVAILABLE
}

fn app() -> Router {
    let items = Router::new().route("/items/{id}", post(handle));
    telemetry::Telemetry::local("example").observe(Router::new().nest("/v1", items), |_| false)
}

#[tokio::test]
async fn concurrent_requests_preserve_only_the_trace_id() {
    let log = Log::default();
    let _capture = log.capture();
    let app = app();
    let (a, b) = tokio::join!(
        app.clone().oneshot(request(Some(PARENT))),
        app.oneshot(request(None))
    );
    assert_eq!(a.unwrap().status(), StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(b.unwrap().status(), StatusCode::SERVICE_UNAVAILABLE);
    let events = log.events();
    assert_eq!(events.len(), 4);
    assert!(!format!("{events:?}").contains("private-"));
    let mut ids = Vec::new();
    for event in events.iter().filter(|e| e["fields"]["event"] == "handled") {
        let span = &event["spans"][0];
        assert_eq!(event["spans"][1]["name"], "operation");
        assert_eq!(span["trace_id"], event["fields"]["trace"]);
        assert_eq!(span["span_id"], event["fields"]["span"]);
        assert_ne!(span["span_id"], "00f067aa0ba902b7");
        assert_eq!(span["service"], "example");
        assert_eq!(span["route"], "/v1/items/{id}");
        assert_eq!(span["method"], "POST");
        let trace_id = span["trace_id"].as_str().unwrap();
        assert_eq!(trace_id.len(), 32);
        assert_ne!(trace_id, "00000000000000000000000000000000");
        ids.push(trace_id);
        let response = events
            .iter()
            .find(|e| e["spans"][0] == *span && e["fields"]["event"] == "response")
            .unwrap();
        assert_eq!(response["fields"]["status"], 503);
        assert_eq!(response["fields"]["outcome"], "responded");
        assert!(response["fields"]["duration_ms"].is_number());
    }
    assert_eq!(ids.len(), 2);
    assert_ne!(ids[0], ids[1]);
    assert!(ids.contains(&"4bf92f3577b34da6a3ce929d0e0e4736"));
}

#[tokio::test]
async fn malformed_and_ambiguous_parents_start_independent_traces() {
    let log = Log::default();
    let _capture = log.capture();
    let app = app();
    let parents = [
        "00-4bf92f3577b34da6a3ce929d0e0e4736-0000000000000000-01",
        "00-4bf92f3577b34da6a3ce929d0e0e4736-f-01",
        "00-4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7-0A",
        "00-4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7-+1",
        "00-4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7-01-",
        "01-4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7-1 -extra",
        PARENT,
    ];
    for parent in parents {
        let mut req = request(Some(parent));
        if parent == PARENT {
            req.headers_mut()
                .append("traceparent", HeaderValue::from_static(PARENT));
        }
        app.clone().oneshot(req).await.unwrap();
    }
    let events = log.events();
    let mut ids = std::collections::HashSet::new();
    for event in &events {
        let id = event["spans"][0]["trace_id"].as_str().unwrap();
        assert_ne!(id, "4bf92f3577b34da6a3ce929d0e0e4736");
        assert_ne!(id, "00000000000000000000000000000000");
        ids.insert(id);
    }
    assert_eq!(ids.len(), parents.len());
}

#[tokio::test]
async fn future_traceparent_version_accepts_an_extension() {
    let log = Log::default();
    let _capture = log.capture();
    let parent = " 01-4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7-01-EXTRA+-more-data ";
    app().oneshot(request(Some(parent))).await.unwrap();

    let events = log.events();
    assert_eq!(events.len(), 2);
    for event in events {
        assert_eq!(
            event["spans"][0]["trace_id"],
            "4bf92f3577b34da6a3ce929d0e0e4736"
        );
    }
}

#[tokio::test]
async fn request_spans_preserve_only_the_supported_method_labels() {
    let log = Log::default();
    let _capture = log.capture();
    let router = Router::new().fallback(|| async { StatusCode::NO_CONTENT });
    let app = telemetry::Telemetry::local("example").observe(router, |_| false);
    let methods = [
        "GET", "POST", "HEAD", "OPTIONS", "PUT", "PATCH", "DELETE", "CONNECT", "TRACE", "QUERY",
    ];
    for method in methods.into_iter().chain(["CUSTOM", "get"]) {
        let mut req = request(None);
        *req.method_mut() = method.parse().unwrap();
        app.clone().oneshot(req).await.unwrap();
    }
    let events = log.events();
    let labels: Vec<_> = events
        .iter()
        .map(|event| event["spans"][0]["method"].as_str().unwrap())
        .collect();
    assert_eq!(labels, [methods.as_slice(), &["_OTHER", "_OTHER"]].concat());
}

#[tokio::test]
async fn early_rejection_has_no_raw_path_or_extension_method() {
    #[derive(Clone)]
    struct Rejected;
    let log = Log::default();
    let _capture = log.capture();
    let router = Router::new().fallback(|| async {
        let mut response = StatusCode::SERVICE_UNAVAILABLE.into_response();
        response.extensions_mut().insert(Rejected);
        response
    });
    let app = telemetry::Telemetry::local("example").observe(router, |response| {
        response.extensions().get::<Rejected>().is_some()
    });
    let mut req = request(None);
    *req.method_mut() = "private-method".parse().unwrap();
    app.oneshot(req).await.unwrap();
    let events = log.events();
    assert_eq!(events.len(), 1);
    assert!(!format!("{events:?}").contains("private-"));
    assert!(events[0]["spans"][0].get("route").is_none());
    assert_eq!(events[0]["spans"][0]["method"], "_OTHER");
    assert_eq!(events[0]["fields"]["status"], 503);
    assert_eq!(events[0]["fields"]["outcome"], "admission_rejected");
}
