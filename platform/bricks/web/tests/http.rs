use std::{net::SocketAddr, sync::Arc, time::Duration};

use axum::{
    Router,
    body::Bytes,
    extract::{DefaultBodyLimit, rejection::BytesRejection},
    routing::{get, post},
};
use futures_util::FutureExt;
use serde_json::Value;
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::{TcpListener, TcpStream},
    sync::{Notify, oneshot},
    time::{Instant, timeout},
};
use web::{
    InvalidLimits, JsonObject, JsonResponse, Limits, Problem, Server, ServerError, Transport,
};

const WAIT: Duration = Duration::from_secs(5);

fn limits() -> Limits {
    Limits {
        max_connections: 4,
        max_in_flight: 1,
        max_body_bytes: 64,
        header_timeout: Duration::from_secs(1),
        request_timeout: Duration::from_secs(2),
        write_timeout: Duration::from_secs(1),
        idle_timeout: Duration::from_secs(3),
        withdraw: Duration::ZERO,
        drain: Duration::from_secs(3),
    }
}

async fn run(
    app: Router,
    limits: Limits,
    client: impl AsyncFnOnce(SocketAddr, oneshot::Sender<Instant>),
) -> Result<(), ServerError> {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let (stop, shutdown) = oneshot::channel();
    let server = Server::new(app, Transport::Loopback, limits, std::convert::identity)
        .expect("valid HTTP fixture limits")
        .serve(listener, async { shutdown.await.unwrap() });
    timeout(WAIT, async { tokio::join!(server, client(addr, stop)).0 })
        .await
        .unwrap()
}

async fn send(addr: SocketAddr, request: &str) -> TcpStream {
    let mut socket = TcpStream::connect(addr).await.unwrap();
    socket.write_all(request.as_bytes()).await.unwrap();
    socket
}

async fn reply(mut socket: TcpStream, status: u16) -> String {
    let mut text = String::new();
    socket.read_to_string(&mut text).await.unwrap();
    assert!(text.starts_with(&format!("HTTP/1.1 {status} ")), "{text}");
    text
}

async fn request(addr: SocketAddr, target: &str, status: u16) -> String {
    let socket = send(
        addr,
        &format!("{target} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n"),
    )
    .await;
    reply(socket, status).await
}

fn problem(response: &str, status: u16, code: &str) {
    let (headers, body) = response.split_once("\r\n\r\n").unwrap();
    assert!(headers.contains("content-type: application/problem+json"));
    assert!(headers.contains("cache-control: no-store"));
    let body: Value = serde_json::from_str(body).unwrap();
    assert_eq!(body["status"], status);
    assert_eq!(body["code"], code);
}

#[tokio::test]
async fn native_bytes_and_json_share_the_configured_body_limit() {
    async fn echo(body: Result<Bytes, BytesRejection>) -> Result<Bytes, Problem> {
        Ok(body?)
    }

    let app = Router::new().route("/bytes", post(echo)).route(
        "/json",
        post(|JsonObject(value): JsonObject<Value>| async move { JsonResponse(value) })
            .layer(DefaultBodyLimit::max(3)),
    );
    let mut limits = limits();
    limits.max_body_bytes = 2;
    run(app, limits, async |addr, stop| {
        for path in ["/bytes", "/json"] {
            let headers = format!("POST {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\nContent-Type: application/json\r\n");
            let exact = send(addr, &format!("{headers}Content-Length: 2\r\n\r\n{{}}")).await;
            let response = reply(exact, 200).await;
            let (_, body) = response.split_once("\r\n\r\n").unwrap();
            if path == "/bytes" {
                assert_eq!(body, "{}");
            } else {
                assert_eq!(serde_json::from_str::<Value>(body).unwrap(), serde_json::json!({}));
            }
            for upload in [
                "Content-Length: 3\r\n\r\n{} ",
                "Transfer-Encoding: chunked\r\n\r\n2\r\n{}\r\n1\r\n \r\n0\r\n\r\n",
            ] {
                let socket = send(addr, &format!("{headers}{upload}")).await;
                problem(&reply(socket, 413).await, 413, "too_large");
            }
        }
        stop.send(Instant::now()).unwrap();
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn json_read_failure_is_a_bad_request_without_transport_details() {
    use axum::{Extension, body::Body, http::Request};
    use tower::ServiceExt;

    let app = Router::new()
        .route("/", post(|_: JsonObject<Value>| async {}))
        .layer(Extension(web::BodyLimit(64)));
    let body = Body::from_stream(futures_util::stream::once(async {
        Err::<Bytes, _>(std::io::Error::other("private transport detail"))
    }));
    let request = Request::post("/")
        .header("content-type", "application/json")
        .body(body)
        .unwrap();
    let response = app.oneshot(request).await.unwrap();
    assert_eq!(response.status(), 400);
    let bytes = axum::body::to_bytes(response.into_body(), 1024)
        .await
        .unwrap();
    let problem: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(problem["code"], "invalid_request");
    assert!(!problem.to_string().contains("private"));
}

#[tokio::test]
async fn json_requests_require_an_object_but_responses_can_be_arrays() {
    let app = Router::new().route(
        "/wrap",
        post(|JsonObject(value): JsonObject<Value>| async move { JsonResponse([value]) }),
    );
    run(app, limits(), async |addr, stop| {
        let headers = "POST /wrap HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: 2\r\n\r\n";
        let array = send(addr, &format!("{headers}[]")).await;
        problem(&reply(array, 400).await, 400, "invalid_request");
        let object = send(addr, &format!("{headers}{{}}")).await;
        let response = reply(object, 200).await;
        let (headers, body) = response.split_once("\r\n\r\n").unwrap();
        assert!(headers.contains("content-type: application/json"));
        assert!(headers.contains("cache-control: no-store"));
        assert_eq!(serde_json::from_str::<Value>(body).unwrap(), serde_json::json!([{}]));
        stop.send(Instant::now()).unwrap();
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn unrepresentable_json_is_a_sanitized_server_error() {
    let app = Router::new().route(
        "/invalid",
        get(|| async { JsonResponse(std::collections::BTreeMap::from([((1, 2), "private")])) }),
    );
    run(app, limits(), async |addr, stop| {
        let response = request(addr, "GET /invalid", 500).await;
        problem(&response, 500, "internal");
        assert!(!response.contains("private"));
        stop.send(Instant::now()).unwrap();
    })
    .await
    .unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_handler_finishing_in_a_late_poll_cannot_return_success() {
    let app = Router::new().route(
        "/late",
        get(|| async {
            tokio::task::block_in_place(|| std::thread::sleep(Duration::from_millis(80)));
            "late success"
        }),
    );
    let limits = Limits {
        request_timeout: Duration::from_millis(30),
        ..limits()
    };
    run(app, limits, async |addr, stop| {
        problem(&request(addr, "GET /late", 503).await, 503, "unavailable");
        stop.send(Instant::now()).unwrap();
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn header_size_is_limited_to_32_kib() {
    run(Router::new(), limits(), async |addr, stop| {
        for (kib, status) in [(31, 200), (33, 431)] {
            let raw = format!(
                "GET /livez HTTP/1.1\r\nHost: localhost\r\nX-Test: {}\r\n\r\n",
                "a".repeat(kib * 1024)
            );
            let mut socket = BufReader::new(send(addr, &raw).await);
            headers(&mut socket, status).await;
        }
        stop.send(Instant::now()).unwrap();
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn admission_precedes_extraction_across_routes_and_recovers_on_disconnect() {
    let entered = Arc::new(Notify::new());
    let release = Arc::new(Notify::new());
    let app = Router::new()
        .route(
            "/hold",
            get({
                let entered = entered.clone();
                let release = release.clone();
                move || async move {
                    entered.notify_one();
                    release.notified().await;
                }
            }),
        )
        .route(
            "/parse",
            post(|JsonObject(value): JsonObject<Value>| async move { JsonResponse(value) }),
        );
    run(app, limits(), async |addr, stop| {
        let hold = "GET /hold HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n";
        let first = send(addr, hold).await;
        entered.notified().await;
        let malformed = send(addr, "POST /parse HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: 1\r\n\r\n!").await;
        problem(&reply(malformed, 503).await, 503, "unavailable");
        request(addr, "GET /readyz", 200).await;
        request(addr, "GET /livez", 200).await;
        release.notify_one();
        reply(first, 200).await;
        request(addr, "GET /readyz", 200).await;
        let second = send(addr, hold).await;
        entered.notified().await;
        drop(second);
        timeout(Duration::from_secs(1), async {
            loop {
                let mut socket = send(addr, "POST /parse HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/json\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}").await;
                let mut text = String::new();
                socket.read_to_string(&mut text).await.unwrap();
                if text.starts_with("HTTP/1.1 200 ") { break }
                assert!(text.starts_with("HTTP/1.1 503 "));
            }
        }).await.unwrap();
        request(addr, "POST /parse", 415).await;
        stop.send(Instant::now()).unwrap();
    }).await.unwrap();
}

#[tokio::test]
async fn installing_fallbacks_before_product_middleware_preserves_preflight() {
    use axum::{
        extract::Request,
        http::{Method, StatusCode},
        middleware::{self, Next},
        response::IntoResponse,
    };

    let routes = Router::new().route("/example", post(|| async {}));
    let app = web::with_fallbacks(routes).layer(middleware::from_fn(
        |req: Request, next: Next| async move {
            if req.method() == Method::OPTIONS {
                return StatusCode::NO_CONTENT.into_response();
            }
            next.run(req).await
        },
    ));
    run(app, limits(), async |addr, stop| {
        request(addr, "OPTIONS /example", 204).await;
        problem(
            &request(addr, "GET /example", 405).await,
            405,
            "method_not_allowed",
        );
        stop.send(Instant::now()).unwrap();
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn probes_reserve_only_exact_paths_and_never_serve_a_head_body() {
    let app = Router::new()
        .route("/livez", get(|| async { "shadow" }))
        .route("/readyz", post(|| async { "shadow" }));
    run(app, limits(), async |addr, stop| {
        for probe in ["livez", "readyz"] {
            for target in [format!("GET /{probe}?quiet"), format!("GET /{probe}")] {
                assert!(request(addr, &target, 200).await.ends_with("\r\n\r\n"));
            }
            let head = request(addr, &format!("HEAD /{probe}"), 405).await;
            assert!(head.ends_with("\r\n\r\n"));
            assert!(head.contains("allow: GET"));
            request(addr, &format!("POST /{probe}"), 405).await;
            request(addr, &format!("GET /{probe}/"), 404).await;
        }
        request(addr, "GET /%6civez", 404).await;
        request(addr, "GET /ready%7a", 404).await;
        stop.send(Instant::now()).unwrap();
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn impossible_limits_and_plaintext_outside_loopback_are_rejected() {
    let long_phase = Duration::MAX / 3;
    assert!(Instant::now().checked_add(long_phase).is_some());
    for invalid in [
        Limits {
            max_connections: 0,
            ..limits()
        },
        Limits {
            max_in_flight: usize::MAX,
            ..limits()
        },
        Limits {
            idle_timeout: Duration::MAX,
            ..limits()
        },
        Limits {
            withdraw: Duration::MAX,
            ..limits()
        },
        Limits {
            drain: Duration::ZERO,
            ..limits()
        },
        Limits {
            drain: Duration::MAX,
            ..limits()
        },
        Limits {
            withdraw: long_phase,
            drain: long_phase,
            ..limits()
        },
    ] {
        assert_eq!(
            Server::new(
                Router::new(),
                Transport::Loopback,
                invalid,
                std::convert::identity
            )
            .err(),
            Some(InvalidLimits)
        );
    }
    let listener = TcpListener::bind("0.0.0.0:0").await.unwrap();
    let server = Server::new(
        Router::new(),
        Transport::Loopback,
        limits(),
        std::convert::identity,
    )
    .unwrap();
    let outcome = server.serve(listener, async { Instant::now() }).await;
    assert_eq!(outcome, Err(ServerError::NonLoopback));
}

#[tokio::test]
async fn a_handler_that_ignores_a_complete_upload_cannot_blame_the_client() {
    let app = Router::new().route("/pending", post(std::future::pending::<()>));
    let limits = Limits {
        request_timeout: Duration::from_millis(100),
        ..limits()
    };
    run(app, limits, async |addr, stop| {
        let socket = send(
            addr,
            "POST /pending HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\nContent-Length: 1\r\n\r\nx",
        )
        .await;
        problem(&reply(socket, 503).await, 503, "unavailable");
        stop.send(Instant::now()).unwrap();
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn abandoning_a_pending_upload_does_not_make_later_work_a_client_timeout() {
    let app = Router::new().route(
        "/optional",
        post(|request: axum::extract::Request| async move {
            use axum::extract::FromRequest;
            assert!(
                JsonObject::<Value>::from_request(request, &())
                    .now_or_never()
                    .is_none()
            );
            std::future::pending::<()>().await
        }),
    );
    let limits = Limits {
        request_timeout: Duration::from_millis(100),
        ..limits()
    };
    run(app, limits, async |addr, stop| {
        let socket = send(
            addr,
            "POST /optional HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/json\r\nContent-Length: 1\r\n\r\n",
        )
        .await;
        problem(&reply(socket, 503).await, 503, "unavailable");
        stop.send(Instant::now()).unwrap();
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn body_read_and_processing_fail_with_distinct_statuses_and_release_capacity() {
    let app = Router::new().route(
        "/parse",
        post(|JsonObject(_): JsonObject<Value>| async { std::future::pending::<()>().await }),
    );
    let limits = Limits {
        request_timeout: Duration::from_millis(300),
        ..limits()
    };
    run(app, limits, async |addr, stop| {
        for (media, body, status, code) in [
            ("text/plain", "", 415, "unsupported_media_type"),
            ("application/json", "{", 408, "request_timeout"),
            ("application/json", "{}", 503, "unavailable"),
        ] {
            let close = if body == "{}" { "Connection: close\r\n" } else { "" };
            let socket = send(addr, &format!("POST /parse HTTP/1.1\r\nHost: localhost\r\n{close}Content-Type: {media}\r\nContent-Length: 2\r\n\r\n{body}")).await;
            let response = if status == 415 {
                timeout(Duration::from_millis(200), reply(socket, status)).await.unwrap()
            } else {
                reply(socket, status).await
            };
            problem(&response, status, code);
            assert!(response.contains("connection: close"));
            request(addr, "POST /parse", 415).await;
        }
        stop.send(Instant::now()).unwrap();
    }).await.unwrap();
}

async fn headers(socket: &mut BufReader<TcpStream>, status: u16) {
    let mut line = String::new();
    socket.read_line(&mut line).await.unwrap();
    assert!(line.starts_with(&format!("HTTP/1.1 {status} ")), "{line}");
    while line != "\r\n" {
        line.clear();
        assert_ne!(socket.read_line(&mut line).await.unwrap(), 0);
    }
}

#[tokio::test]
async fn hyper_drains_a_buffered_body_ignored_by_the_handler_before_reuse() {
    let app = Router::new().route("/ignore", post(|| async { "ignored" }));
    run(app, limits(), async |addr, stop| {
        let requests = concat!(
            "POST /ignore HTTP/1.1\r\nHost: localhost\r\nContent-Length: 4\r\n\r\njunk",
            "GET /livez HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
        );
        let responses = reply(send(addr, requests).await, 200).await;
        assert!(responses.contains("\r\n\r\nignoredHTTP/1.1 200 OK\r\n"));
        stop.send(Instant::now()).unwrap();
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn custom_readers_own_upload_timeout_classification() {
    let app = Router::new().route("/raw", post(|_: axum::body::Bytes| async {}));
    let limits = Limits {
        request_timeout: Duration::from_millis(100),
        ..limits()
    };
    run(app, limits, async |addr, stop| {
        let socket = send(
            addr,
            "POST /raw HTTP/1.1\r\nHost: localhost\r\nContent-Length: 2\r\n\r\nx",
        )
        .await;
        problem(&reply(socket, 503).await, 503, "unavailable");
        request(addr, "POST /raw", 200).await;
        stop.send(Instant::now()).unwrap();
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn empty_body_timeout_keeps_the_connection_reusable() {
    let app = Router::new().route("/wait", get(std::future::pending::<()>));
    let limits = Limits {
        request_timeout: Duration::from_millis(100),
        ..limits()
    };
    run(app, limits, async |addr, stop| {
        let requests = concat!(
            "GET /wait HTTP/1.1\r\nHost: localhost\r\n\r\n",
            "GET /livez HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
        );
        let responses = reply(send(addr, requests).await, 503).await;
        let (timed_out, _) = responses.split_once("HTTP/1.1 200 OK\r\n").unwrap();
        problem(timed_out, 503, "unavailable");
        stop.send(Instant::now()).unwrap();
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn idle_and_partial_headers_release_the_only_socket() {
    let limits = Limits {
        max_connections: 1,
        header_timeout: Duration::from_millis(400),
        idle_timeout: Duration::from_millis(120),
        ..limits()
    };
    run(Router::new(), limits, async |addr, stop| {
        let mut partial = send(addr, "GET /livez HTTP/1.1\r\nHost:").await;
        let mut eof = [0];
        assert_eq!(partial.read(&mut eof).await.unwrap(), 0);
        let mut idle =
            BufReader::new(send(addr, "GET /livez HTTP/1.1\r\nHost: localhost\r\n\r\n").await);
        headers(&mut idle, 200).await;
        let read = timeout(Duration::from_millis(300), idle.read(&mut eof))
            .await
            .unwrap();
        assert_eq!(read.unwrap(), 0);
        request(addr, "GET /readyz", 200).await;
        stop.send(Instant::now()).unwrap();
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn stalled_response_yields_the_only_socket_at_the_write_deadline() {
    let limits = Limits {
        max_connections: 1,
        write_timeout: Duration::from_millis(250),
        ..limits()
    };
    let app = Router::new().route("/large", get(|| async { vec![1u8; 32 * 1024 * 1024] }));
    run(app, limits, async |addr, stop| {
        let mut stalled =
            BufReader::new(send(addr, "GET /large HTTP/1.1\r\nHost: localhost\r\n\r\n").await);
        headers(&mut stalled, 200).await;
        let next = send(
            addr,
            "GET /readyz HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
        )
        .await;
        let mut byte = [0];
        assert!(
            timeout(Duration::from_millis(60), next.peek(&mut byte))
                .await
                .is_err()
        );
        timeout(Duration::from_secs(1), reply(next, 200))
            .await
            .unwrap();
        drop(stalled);
        stop.send(Instant::now()).unwrap();
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn idle_is_not_cut_short_by_the_next_header_budget() {
    let limits = Limits {
        header_timeout: Duration::from_millis(80),
        idle_timeout: Duration::from_secs(2),
        ..limits()
    };
    run(Router::new(), limits, async |addr, stop| {
        let mut client =
            BufReader::new(send(addr, "GET /livez HTTP/1.1\r\nHost: localhost\r\n\r\n").await);
        headers(&mut client, 200).await;
        let mut byte = [0];
        assert!(
            timeout(Duration::from_millis(220), client.read(&mut byte))
                .await
                .is_err()
        );
        client
            .write_all(b"GET /livez HTTP/1.1\r\nHost: local")
            .await
            .unwrap();
        assert_eq!(
            timeout(Duration::from_millis(500), client.read(&mut byte))
                .await
                .unwrap()
                .unwrap(),
            0
        );
        stop.send(Instant::now()).unwrap();
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn withdrawal_disables_reuse_even_with_capacity_and_drains_accepted_requests() {
    let entered = Arc::new(Notify::new());
    let release = Arc::new(Notify::new());
    let app = Router::new().route(
        "/work",
        get({
            let entered = entered.clone();
            let release = release.clone();
            move || async move {
                entered.notify_one();
                release.notified().await;
                "done"
            }
        }),
    );
    let limits = Limits {
        withdraw: Duration::from_millis(500),
        max_in_flight: 2,
        ..limits()
    };
    run(app, limits, async |addr, stop| {
        let work = "GET /work HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n";
        let active = send(addr, work).await;
        entered.notified().await;
        let mut existing =
            BufReader::new(send(addr, "GET /readyz HTTP/1.1\r\nHost: localhost\r\n\r\n").await);
        headers(&mut existing, 200).await;
        stop.send(Instant::now()).unwrap();
        request(addr, "GET /readyz", 503).await;
        request(addr, "GET /livez", 200).await;
        existing.write_all(work.as_bytes()).await.unwrap();
        problem(&reply(existing.into_inner(), 503).await, 503, "unavailable");
        assert!(entered.notified().now_or_never().is_none());
        release.notify_one();
        assert!(reply(active, 200).await.ends_with("done"));
        request(addr, "GET /readyz", 503).await;
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn drain_exhaustion_is_a_failure_and_closes_the_active_socket() {
    let entered = Arc::new(Notify::new());
    let app = Router::new().route(
        "/hold",
        get({
            let entered = entered.clone();
            move || async move {
                entered.notify_one();
                std::future::pending::<()>().await
            }
        }),
    );
    let limits = Limits {
        drain: Duration::from_millis(200),
        ..limits()
    };
    let result = run(app, limits, async |addr, stop| {
        let mut active = send(addr, "GET /hold HTTP/1.1\r\nHost: localhost\r\n\r\n").await;
        entered.notified().await;
        stop.send(Instant::now()).unwrap();
        assert_eq!(
            timeout(Duration::from_secs(1), active.read(&mut [0]))
                .await
                .unwrap()
                .unwrap(),
            0
        );
    })
    .await;
    assert_eq!(result, Err(ServerError::DrainTimeout));
}

#[tokio::test]
async fn pipelined_partial_headers_cannot_outlive_idle_plus_header_time() {
    let limits = Limits {
        idle_timeout: Duration::from_millis(180),
        header_timeout: Duration::from_millis(100),
        ..limits()
    };
    run(Router::new(), limits, async |addr, stop| {
        let partial = "GET /livez HTTP/1.1\r\nHost: localhost\r\n\r\nGET /readyz HTTP/1.1\r\nHost:";
        let mut client = BufReader::new(send(addr, partial).await);
        headers(&mut client, 200).await;
        assert_eq!(
            timeout(Duration::from_millis(500), client.read(&mut [0]))
                .await
                .unwrap()
                .unwrap(),
            0
        );
        request(addr, "GET /livez", 200).await;
        stop.send(Instant::now()).unwrap();
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn panic_before_headers_is_safe_and_does_not_replace_product_errors() {
    let app = Router::new()
        .route("/panic", get(|| async { panic!("sensitive detail") }))
        .route(
            "/limit",
            get(|| async {
                Problem::Custom {
                    status: axum::http::StatusCode::CONFLICT,
                    code: "credit_limit",
                }
            }),
        )
        .route(
            "/product",
            get(|| async {
                (
                    axum::http::StatusCode::UNPROCESSABLE_ENTITY,
                    "domain refusal",
                )
            }),
        );
    run(app, limits(), async |addr, stop| {
        let failure = request(addr, "GET /panic", 500).await;
        problem(&failure, 500, "internal");
        assert!(!failure.contains("sensitive detail"));
        problem(&request(addr, "GET /limit", 409).await, 409, "credit_limit");
        assert!(
            request(addr, "GET /product", 422)
                .await
                .ends_with("domain refusal")
        );
        request(addr, "GET /readyz", 200).await;
        stop.send(Instant::now()).unwrap();
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn panic_during_transfer_closes_the_socket_without_a_second_response() {
    use futures_util::{StreamExt, stream};
    let resume = Arc::new(Notify::new());
    let app = Router::new().route(
        "/stream",
        get({
            let resume = resume.clone();
            move || async move {
                let beginning = stream::once(async { Ok::<_, std::io::Error>("first") });
                let rest = stream::once(async move {
                    resume.notified().await;
                    panic!("private");
                });
                axum::body::Body::from_stream(beginning.chain(rest))
            }
        }),
    );
    run(app, limits(), async |addr, stop| {
        let mut socket =
            BufReader::new(send(addr, "GET /stream HTTP/1.1\r\nHost: localhost\r\n\r\n").await);
        headers(&mut socket, 200).await;
        resume.notify_one();
        let mut rest = String::new();
        socket.read_to_string(&mut rest).await.unwrap();
        assert_eq!(rest, "5\r\nfirst\r\n");
        request(addr, "GET /readyz", 200).await;
        stop.send(Instant::now()).unwrap();
    })
    .await
    .unwrap();
}
