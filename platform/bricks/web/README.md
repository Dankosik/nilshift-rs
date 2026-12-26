# Serving finite HTTP/1.1 requests

The HTTP assembly supplies validated limits, a transport and a ready Axum router to `Server::new` before binding. The web brick installs the JSON limit, fallbacks and one admission gate. The observer wraps that gate, so it can distinguish `AdmissionRejected` responses from a handler's own 503. Product handlers own DTOs, domain rules and error codes. Use `Problem::Custom` for the shared problem format or return an ordinary Axum response.

## Which deadline applies

- A connection takes a slot from accept through close, including any TLS handshake. Hyper parses the HTTP messages with a 32 KiB header limit and its default header count limit.
- The first header deadline starts after transport setup. A complete request enters the shared gate without waiting for capacity. The request budget includes upload and handler execution. A timeout with unread bytes yields 408 and closes the connection. A timed-out calculation yields 503.
- Once a finite response is ready, the connection owns its write deadline through flush. The application slot can serve another request. A stalled transfer ends by closing the socket. Streaming and work that must outlive a disconnected caller need separate lifetime rules.
- After flush, idle time runs until the next socket read delivers bytes. That read starts one header deadline. Additional fragments never extend it. Hyper can already hold a partial pipelined header from the previous read in its private buffer. In that case the idle budget still bounds the wait for more bytes, followed by at most one header budget. A complete buffered request can proceed immediately.

## Shutdown

`Server::serve` takes a bound listener and a future yielding the signal's Tokio instant. Resolving it closes admission, including on existing connections. During withdrawal, GET /livez remains available and GET /readyz returns 503. At the end of withdrawal the server drops the listener, cancels incomplete TLS handshakes and requests graceful HTTP shutdown. All connections share one drain deadline measured from the signal plus withdrawal and drain. On `DrainTimeout` the process must report failure. Dropping the connection tasks requests cancellation and cannot interrupt arbitrary synchronous work.

Signals and deadlines require a runnable Tokio runtime. Keep blocking work off its worker threads. The drain timeout test runs with two workers and deliberately stalls one connection inside `block_in_place`. This lets Tokio hand off scheduling while the handler stays blocked past the deadline. The test does not cover a fully blocked runtime.
