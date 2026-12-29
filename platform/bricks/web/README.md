# Serving finite HTTP/1.1 requests

The HTTP assembly supplies limits, a transport and a ready Axum router to `Server::new` before binding. The constructor returns `InvalidLimits` for invalid numeric limits, including timeouts, or an unsupported ALPN protocol in the TLS configuration. A running server reports `ServerError` through `serve`.

When using `web` directly, enable Axum's `matched-path` feature if your observer reads `MatchedPath`. For TLS, enable `web/tls` and choose the Rustls provider when building your `ServerConfig`. Leave ALPN empty or advertise only `http/1.1`. The standard assembly gets these choices from `telemetry` and `tls`.

The web brick installs the request body limit, fallbacks and one admission gate. The observer wraps that gate and calls `web::was_admission_rejected` to distinguish a capacity or withdrawal refusal from a handler's own 503 or a request timeout. Product handlers own DTOs, domain rules and error codes. Use `Problem::Custom` for the shared problem format or return an ordinary Axum response.

`Server::new` calls `with_fallbacks` to replace the supplied router's top-level fallback for unknown paths. For unsupported methods, it replaces the default fallback on each `MethodRouter` already registered with that router and preserves explicit method fallbacks.

For middleware that handles an otherwise unsupported method, install the method fallback before applying the layer. For example, return `web::with_fallbacks(routes).layer(cors)` for CORS preflights on registered routes. Axum keeps the layered explicit method fallback when the server installs its defaults. If a native extractor such as `Path<u32>` can reject input, accept its `Result` in the handler and map the rejection to `Problem::InvalidRequest`. The runner preserves the responses returned by matched routes.

A custom observer runs outside the admission timer. Bound its own asynchronous work and avoid waiting for a diagnostics sink on the request path. The standard observer submits events without waiting for a writer.

## Request body limits

The runner sets Axum's `DefaultBodyLimit` to `max_body_bytes` for extractors such as `Bytes` and `String`. A route can override this default. A handler that reads raw `Body` frames must enforce the supplied `web::BodyLimit` itself.

Axum's `Bytes` extractor returns its native rejection by default. To use the shared problem format, accept `Result<Bytes, BytesRejection>` and use `?` in a handler returning `Result<_, web::Problem>`. Oversized bodies produce 413 and other read errors produce 400.

## JSON requests and responses

`web::JsonObject<T>` requires one JSON object within the byte limit, even for `JsonObject<Value>`. Serde can decode a positional array into a named struct. Checking for an opening brace before deserialization keeps arrays outside the request contract. Return `web::JsonResponse<T>` for values representable in JSON. Serialization errors, including map keys that cannot be encoded as strings, return a 500 `internal` problem. Both responses use `Cache-Control: no-store`.

Send exactly one `Content-Type` of `application/json` with an optional UTF-8 charset and omit `Content-Encoding`. The extractor uses `mediatype` and accepts the registered names `UTF-8` and `csUTF8`, including quoted values. A repeated separator such as `application/json;; charset=UTF-8`, duplicate charset declarations and unsupported headers return 415 before the extractor reads the body.

`JsonObject` uses the runner's `web::BodyLimit` even if a route changes Axum's default. If you call the router directly, for example in a test with `oneshot`, install the JSON limit in bytes yourself.

```rust
router.layer(axum::Extension(web::BodyLimit(max_body_bytes)))
```

After validating `Content-Type` and `Content-Encoding`, the extractor looks up `BodyLimit` and returns 500 with code `internal` if it is missing. It then checks `Content-Length` when present and enforces the limit as it reads the body.

## Which deadline applies

- A connection takes a slot from accept through close, including any TLS handshake. Hyper parses the HTTP messages with a 32 KiB header limit and its default header count limit.
- The first header deadline starts after transport setup. A request enters the shared gate as soon as its headers are complete, without waiting for capacity. The request budget includes upload and handler execution.
- For requests with a body, admission refusals and responses with status 408, 413 or 415 explicitly signal `Connection: close`. Clients can then reconnect even when the response arrives before they finish sending. For other responses Hyper can drain a discarded body and reuse the connection or close it if draining cannot finish. Custom handlers rejecting an upload early can signal closure themselves.
- Once a finite response is ready, the connection owns its write deadline through the final flush. Hyper can flush intermediate buffers while it still owns the body. The application slot can serve another request. A stalled transfer ends by closing the socket. Streaming and work that must outlive a disconnected caller need separate lifetime rules.
- After flush, idle time runs until the next socket read delivers bytes. That read starts one header deadline. Additional fragments never extend it. Hyper can already hold a partial pipelined header from the previous read in its private buffer. In that case the idle budget still bounds the wait for more bytes, followed by at most one header budget. A complete buffered request can proceed immediately.

The web brick disables Hyper's header timer because it starts when Hyper first polls for a request head, which can happen before a keep-alive read delivers bytes.

Keep the client write side open until the response arrives. Hyper treats an early EOF as a disconnect so abandoned handlers release capacity promptly. A TCP half-close or TLS `close_notify` can therefore cancel a complete request before its response is written.

An incomplete upload awaiting bytes in `JsonObject` times out with 408. The gate returns 503 when other work exhausts the request budget, including a custom body reader. A route with its own reader can return 408 itself if it needs to distinguish an upload timeout.

Tokio polls the handler before its timeout timer. A handler can finish in a poll that runs past the deadline, so the gate accepts a normal reply only if the clock is still strictly before the deadline. A caught handler panic takes precedence and returns 500. Later requests can still observe changes the handler made to shared state. The product owns recovery of that state.

When a phase change and the old timer are both ready, the deadline watcher processes the change first. When the current phase expires, the watcher takes priority over polling the connection again.

## Shutdown

`Server::serve` takes a bound listener and a future yielding the signal's Tokio instant. Resolving it closes admission, including on existing connections. During withdrawal, GET /livez returns 200 and GET /readyz returns 503 on accepted connections. Probes do not take application permits. New probe connections share the same socket limit as clients and can wait through withdrawal if all slots are occupied.

Readiness stays at 200 when all application slots are occupied. Excess application requests immediately receive 503 with the `admission_rejected` outcome. Use that signal to monitor saturation. A successful readiness probe does not reserve a slot or guarantee capacity for the next request.

At the end of withdrawal the server drops the listener, cancels incomplete TLS handshakes and requests graceful HTTP shutdown. All connections share one drain deadline measured from the signal plus withdrawal and drain. A late completion fails the drain even when the supervisor runs later. A timeout after a terminal accept error retains the I/O category. Dropping the connection tasks requests cancellation and cannot interrupt arbitrary synchronous work.

If the listener fails during withdrawal, draining starts immediately and keeps the signal-based deadline. If it fails before a signal, the drain budget starts at the failure.

The accept loop owns the only watch sender and gives each connection a cloned receiver. After closing the listener, it drops the sender to wake TLS handshakes and HTTP connections waiting on `changed()`.

Signals and deadlines require a runnable Tokio runtime. Keep blocking work off its worker threads. The drain timeout test runs with two workers and deliberately stalls one connection inside `block_in_place`. This lets Tokio hand off scheduling while the handler stays blocked past the deadline. The test does not cover a fully blocked runtime.
