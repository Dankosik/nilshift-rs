use axum::{
    Extension, Router,
    body::{Body, to_bytes},
    http::{Request, header},
    response::{IntoResponse, Response},
};
use serde_json::{Value, json};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    time::{Duration, timeout},
};
use tower::ServiceExt;
use web::{BodyLimit, Problem, with_fallbacks};

fn app(limit: usize) -> Router {
    with_fallbacks(standalone::router()).layer(Extension(BodyLimit(limit)))
}

async fn post(body: impl Into<Body>) -> Response {
    app(128)
        .oneshot(
            Request::post("/v1/double")
                .header(header::CONTENT_TYPE, "application/json")
                .body(body.into())
                .unwrap(),
        )
        .await
        .unwrap()
}

async fn json_body(response: Response, status: u16, media: &str) -> Value {
    assert_eq!(response.status(), status);
    assert_eq!(response.headers()[header::CONTENT_TYPE], media);
    assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
    let bytes = to_bytes(response.into_body(), 1024).await.unwrap();
    serde_json::from_slice(&bytes).unwrap()
}

#[tokio::test]
async fn widens_before_doubling() {
    for (input, result) in [
        (0, 0),
        (5, 10),
        (i32::MIN, -4294967296_i64),
        (i32::MAX, 4294967294),
    ] {
        let response = post(json!({"value": input}).to_string()).await;
        assert_eq!(
            json_body(response, 200, "application/json").await,
            json!({"result": result})
        );
    }
}

async fn problem(response: Response, status: u16, code: &str) {
    let body = json_body(response, status, "application/problem+json").await;
    assert_eq!(body["status"], status);
    assert_eq!(body["code"], code);
    assert!(body["title"].as_str().is_some_and(|s| !s.is_empty()));
    assert_eq!(body.as_object().unwrap().len(), 3);
}

#[tokio::test]
async fn requires_one_closed_object_with_an_integer_token() {
    let response = post(r#"{"value":-0}"#).await;
    assert_eq!(
        json_body(response, 200, "application/json").await,
        json!({"result":0})
    );
    for input in [
        r#"{"value":-0.0}"#,
        r#"{"value":-0e0}"#,
        r#"{"value":00}"#,
        "",
        "{}",
        "null",
        "[5]",
        r#"{"value":null}"#,
        r#"{"value":"5"}"#,
        r#"{"value":true}"#,
        r#"{"value":-2147483649}"#,
        r#"{"value":2147483648}"#,
        r#"{"value":1.5}"#,
        r#"{"value":1.0}"#,
        r#"{"value":1e0}"#,
        r#"{"value":5,"extra":"private"}"#,
        r#"{"value":5,"value":6}"#,
        r#"{"Value":5}"#,
        r#"{"value":5}{}"#,
        r#"{"value":5"#,
    ] {
        problem(post(input).await, 400, "invalid_request").await;
    }
    problem(
        post(b"{\"value\":5}\xff".as_slice()).await,
        400,
        "invalid_request",
    )
    .await;
}

#[tokio::test]
async fn only_json_with_optional_utf8_is_supported() {
    for media in [
        "Application/JSON",
        "application/json;charset=utf-8",
        "application/json;  charset=utf-8",
        "application/json; \tcharset=utf-8",
        "application/json ; charset=utf-8",
        "application/json;\tcharset=utf-8",
        "Application/JSON; CHARSET=Utf-8",
        r#"application/json;charset="UTF-8""#,
        "application/json; charset=utf-8 ;",
        r#"application/json; charset="UT\F-8""#,
        "application/json; charset=csUTF8",
    ] {
        let request = Request::post("/v1/double?value=7")
            .header(header::CONTENT_TYPE, media)
            .body(Body::from(r#"{"value":5}"#))
            .unwrap();
        let response = app(128).oneshot(request).await.unwrap();
        assert_eq!(
            json_body(response, 200, "application/json").await,
            json!({"result":10})
        );
    }
    let json_request =
        || Request::post("/v1/double").header(header::CONTENT_TYPE, "application/json");
    for builder in [
        Request::post("/v1/double"),
        Request::post("/v1/double").header(header::CONTENT_TYPE, "text/json"),
        Request::post("/v1/double").header(header::CONTENT_TYPE, "application/problem+json"),
        Request::post("/v1/double").header(header::CONTENT_TYPE, "application/json+xml"),
        Request::post("/v1/double").header(header::CONTENT_TYPE, "application/json; foo=utf-8"),
        Request::post("/v1/double").header(header::CONTENT_TYPE, "application/jsonx"),
        Request::post("/v1/double").header(header::CONTENT_TYPE, "application/json; charset"),
        Request::post("/v1/double")
            .header(header::CONTENT_TYPE, "application/json;; charset=UTF-8"),
        Request::post("/v1/double").header(
            header::CONTENT_TYPE,
            r#"application/json; charset="utf;-8""#,
        ),
        Request::post("/v1/double")
            .header(header::CONTENT_TYPE, "application/json; charset =utf-8"),
        Request::post("/v1/double")
            .header(header::CONTENT_TYPE, "application/json; charset=;utf-8"),
        Request::post("/v1/double")
            .header(header::CONTENT_TYPE, "application/json; charset=latin1"),
        Request::post("/v1/double").header(header::CONTENT_TYPE, "application/json; foo=bar"),
        Request::post("/v1/double").header(
            header::CONTENT_TYPE,
            "application/json; charset=utf-8; charset=utf-8",
        ),
        Request::post("/v1/double")
            .header(header::CONTENT_TYPE, "application/json, application/json"),
        json_request().header(header::CONTENT_TYPE, "application/json"),
        json_request().header(header::CONTENT_ENCODING, "identity"),
    ] {
        let request = builder.body(Body::from("{")).unwrap();
        problem(
            app(128).oneshot(request).await.unwrap(),
            415,
            "unsupported_media_type",
        )
        .await;
    }
}

#[tokio::test]
async fn json_checks_media_type_and_body_budget_before_parsing_content_length() {
    for (router, media, status, code) in [
        (
            standalone::router(),
            "text/plain",
            415,
            "unsupported_media_type",
        ),
        (standalone::router(), "application/json", 500, "internal"),
        (app(128), "application/json", 400, "invalid_request"),
    ] {
        let request = Request::post("/v1/double")
            .header(header::CONTENT_TYPE, media)
            .header(header::CONTENT_LENGTH, "invalid")
            .body(Body::from(r#"{"value":5}"#))
            .unwrap();
        problem(router.oneshot(request).await.unwrap(), status, code).await;
    }
}

#[tokio::test]
async fn limits_actual_bytes_and_requires_an_installed_budget() {
    let request = || {
        Request::post("/v1/double")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(r#"{"value":5} "#))
            .unwrap()
    };
    let response = app(12).oneshot(request()).await.unwrap();
    assert_eq!(
        json_body(response, 200, "application/json").await,
        json!({"result":10})
    );
    problem(app(11).oneshot(request()).await.unwrap(), 413, "too_large").await;
    let response = standalone::router().oneshot(request()).await.unwrap();
    problem(response, 500, "internal").await;
}

#[tokio::test]
async fn fallbacks_preserve_allow_and_omit_the_head_body() {
    for (path, status, code) in [
        ("/unknown", 404, "not_found"),
        ("/v1/double", 405, "method_not_allowed"),
    ] {
        for method in ["GET", "HEAD"] {
            let request = Request::builder()
                .method(method)
                .uri(path)
                .body(Body::empty())
                .unwrap();
            let response = app(128).oneshot(request).await.unwrap();
            assert_eq!(response.status(), status);
            if status == 405 {
                assert_eq!(response.headers()[header::ALLOW], "POST");
            }
            if method == "HEAD" {
                assert!(
                    to_bytes(response.into_body(), 1024)
                        .await
                        .unwrap()
                        .is_empty()
                );
            } else {
                problem(response, status, code).await;
            }
        }
    }
}

#[tokio::test]
async fn openapi_operation_matches_the_mounted_router() {
    let spec: openapiv3::OpenAPI =
        serde_json::from_str(include_str!("../contracts/openapi.json")).unwrap();
    let mut operations = spec.operations();
    let (path, method, operation) = operations.next().unwrap();
    assert!(operations.next().is_none());
    assert_eq!((path, method), ("/v1/double", "post"));
    assert_eq!(operation.operation_id.as_deref(), Some("double"));
    std::assert_matches!(operation.security.as_deref(), Some([]));
    let input = operation.request_body.as_ref().unwrap().as_item().unwrap();
    assert!(input.required);
    let example = input.content["application/json"].example.as_ref().unwrap();
    let request = Request::post(path)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(example.to_string()))
        .unwrap();
    let response = app(128).oneshot(request).await.unwrap();
    let actual = json_body(response, 200, "application/json").await;
    let ok = operation.responses.responses[&openapiv3::StatusCode::Code(200)]
        .as_item()
        .unwrap();
    assert_eq!(Some(actual), ok.content["application/json"].example);
}

#[tokio::test]
async fn openapi_errors_match_the_problem_responses() {
    let spec: Value = serde_json::from_str(include_str!("../contracts/openapi.json")).unwrap();
    let responses = &spec["paths"]["/v1/double"]["post"]["responses"];
    for (status, problem) in [
        (400, Problem::InvalidRequest),
        (405, Problem::MethodNotAllowed),
        (408, Problem::RequestTimeout),
        (413, Problem::TooLarge),
        (415, Problem::UnsupportedMediaType),
        (500, Problem::Internal),
        (503, Problem::Unavailable),
    ] {
        let actual = json_body(problem.into_response(), status, "application/problem+json").await;
        let response = &responses[status.to_string()];
        let media = &response["content"]["application/problem+json"];
        assert_eq!(
            media["example"]["status"], actual["status"],
            "HTTP {status}"
        );
        assert_eq!(media["example"]["code"], actual["code"], "HTTP {status}");
        assert_eq!(media["schema"]["$ref"], "#/components/schemas/Problem");
        assert_eq!(
            response["headers"]["Cache-Control"]["$ref"],
            "#/components/headers/NoStore"
        );
    }
    let no_store = &spec["components"]["headers"]["NoStore"];
    assert_eq!(no_store["required"], true);
    assert_eq!(no_store["schema"]["enum"], json!(["no-store"]));
    let allow = &responses["405"]["headers"]["Allow"];
    assert_eq!(allow["required"], true);
    assert_eq!(allow["schema"]["enum"], json!(["POST"]));
}

#[test]
fn openapi_documents_the_wire_ranges_and_problem_fields() {
    let spec: Value = serde_json::from_str(include_str!("../contracts/openapi.json")).unwrap();
    let schemas = &spec["components"]["schemas"];
    for (name, field, min, max) in [
        ("DoubleRequest", "value", -2147483648_i64, 2147483647_i64),
        ("DoubleResponse", "result", -4294967296, 4294967294),
    ] {
        let schema = &schemas[name];
        assert_eq!(schema["required"], json!([field]));
        assert_eq!(schema["additionalProperties"], false);
        let number = &schema["properties"][field];
        assert_eq!(number["type"], "integer");
        assert_eq!(number["minimum"], min);
        assert_eq!(number["maximum"], max);
    }
    let required = schemas["Problem"]["required"].as_array().unwrap();
    for field in ["status", "code", "title"] {
        assert!(required.iter().any(|key| key == field));
    }
}

#[tokio::test]
async fn loopback_limits_chunked_uploads_and_rejects_headers_before_reading() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let (stop, shutdown) = tokio::sync::oneshot::channel::<()>();
    let server = axum::serve(listener, app(12)).with_graceful_shutdown(async {
        let _ = shutdown.await;
    });
    let client = async {
        for (media, upload, status, expected) in [
            (
                "application/json",
                "Content-Length: 12\r\n\r\n{\"value\":5} ",
                200,
                json!(10),
            ),
            (
                "application/json",
                "Transfer-Encoding: chunked\r\n\r\nb\r\n{\"value\":5}\r\n1\r\n \r\n0\r\n\r\n",
                200,
                json!(10),
            ),
            (
                "application/json",
                "Transfer-Encoding: chunked\r\n\r\nb\r\n{\"value\":5}\r\n2\r\n  \r\n0\r\n\r\n",
                413,
                json!("too_large"),
            ),
            (
                "application/json",
                "Content-Length: 13\r\n\r\n",
                413,
                json!("too_large"),
            ),
            (
                "text/plain",
                "Content-Length: 12\r\n\r\n",
                415,
                json!("unsupported_media_type"),
            ),
        ] {
            let mut socket = TcpStream::connect(addr).await.unwrap();
            let request = format!(
                "POST /v1/double HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\nContent-Type: {media}\r\n{upload}"
            );
            socket.write_all(request.as_bytes()).await.unwrap();
            let mut reply = String::new();
            socket.read_to_string(&mut reply).await.unwrap();
            assert!(reply.starts_with(&format!("HTTP/1.1 {status} ")), "{reply}");
            let (_, body) = reply.split_once("\r\n\r\n").unwrap();
            let actual: Value = serde_json::from_str(body).unwrap();
            if status == 200 {
                assert_eq!(actual, json!({"result":expected}));
            } else {
                assert_eq!(actual["code"], expected);
            }
        }
        stop.send(()).unwrap();
    };
    timeout(Duration::from_secs(5), async {
        let (result, ()) = tokio::join!(async { server.await }, client);
        result.unwrap();
    })
    .await
    .unwrap();
}
