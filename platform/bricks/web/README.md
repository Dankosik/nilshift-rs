# Serving finite HTTP/1.1 requests

The HTTP assembly supplies limits, a transport and a ready Axum router to `Server::new` before binding. The constructor returns `InvalidLimits` if validation fails. A running server reports `ServerError` through `serve`.

When using `web` directly, enable Axum's `matched-path` feature if your observer reads `MatchedPath`. For TLS, enable `web/tls` and choose the Rustls provider when building your `ServerConfig`. The standard assembly gets these choices from `telemetry` and `tls`.

The web brick installs the JSON limit, fallbacks and one admission gate. The observer wraps that gate and calls `web::was_admission_rejected` to distinguish a capacity or withdrawal refusal from a handler's own 503 or a request timeout. Product handlers own DTOs, domain rules and error codes. Use `Problem::Custom` for the shared problem format or return an ordinary Axum response.

`Server::new` calls `with_fallbacks` to replace the supplied router's top-level fallback for unknown paths. For unsupported methods, it replaces the default fallback on each `MethodRouter` already registered with that router and preserves explicit method fallbacks.

## JSON requests and responses

`web::JsonObject<T>` requires one JSON object within the byte limit, even for `JsonObject<Value>`. Serde can decode a positional array into a named struct. Checking for an opening brace before deserialization keeps arrays outside the request contract. Return `web::JsonResponse<T>` to send any serializable value with `Cache-Control: no-store`.

Send exactly one `Content-Type` of `application/json` with an optional UTF-8 charset and omit `Content-Encoding`. The extractor rejects unsupported headers with 415 before reading the body. It trims spaces and tabs around the first semicolon because the MIME parser rejects a space before that delimiter or a tab after it.

The standard runner supplies `web::BodyLimit`. If you call the router directly, for example in a test with `oneshot`, install the limit in bytes yourself.

```rust
router.layer(axum::Extension(web::BodyLimit(max_body_bytes)))
```

After validating `Content-Type` and `Content-Encoding`, the extractor looks up `BodyLimit` and returns 500 with code `internal` if it is missing. It then checks `Content-Length` when present and enforces the limit as it reads the body.

## Which deadline applies

- A connection takes a slot from accept through close, including any TLS handshake. Hyper parses the HTTP messages with a 32 KiB header limit and its default header count limit.
- The first header deadline starts after transport setup. A complete request enters the shared gate without waiting for capacity. The request budget includes upload and handler execution. A timeout with unread bytes yields 408 and closes the connection. A timed-out calculation yields 503.
- Once a finite response is ready, the connection owns its write deadline through flush. The application slot can serve another request. A stalled transfer ends by closing the socket. Streaming and work that must outlive a disconnected caller need separate lifetime rules.
- After flush, idle time runs until the next socket read delivers bytes. That read starts one header deadline. Additional fragments never extend it. Hyper can already hold a partial pipelined header from the previous read in its private buffer. In that case the idle budget still bounds the wait for more bytes, followed by at most one header budget. A complete buffered request can proceed immediately.

The web brick disables Hyper's header timer because it starts when Hyper first polls for a request head, which can happen before a keep-alive read delivers bytes.

Tokio polls the handler before its timeout timer. A handler can finish in a poll that runs past the deadline, so the gate accepts a normal reply only if the clock is still strictly before the deadline. A caught handler panic takes precedence and returns 500. Later requests can still observe changes the handler made to shared state. The product owns recovery of that state.

When a phase change and the old timer are both ready, the deadline watcher processes the change first. When the current phase expires, the watcher takes priority over polling the connection again.

## Shutdown

`Server::serve` takes a bound listener and a future yielding the signal's Tokio instant. Resolving it closes admission, including on existing connections. During withdrawal, GET /livez remains available and GET /readyz returns 503. At the end of withdrawal the server drops the listener, cancels incomplete TLS handshakes and requests graceful HTTP shutdown. All connections share one drain deadline measured from the signal plus withdrawal and drain. On `DrainTimeout` the process must report failure. Dropping the connection tasks requests cancellation and cannot interrupt arbitrary synchronous work.

The accept loop owns the only watch sender and gives each connection a cloned receiver. After closing the listener, it drops the sender to wake TLS handshakes and HTTP connections waiting on `changed()`.

Signals and deadlines require a runnable Tokio runtime. Keep blocking work off its worker threads. The drain timeout test runs with two workers and deliberately stalls one connection inside `block_in_place`. This lets Tokio hand off scheduling while the handler stays blocked past the deadline. The test does not cover a fully blocked runtime.
