# HTTP diagnostics

The process calls `install()` once and keeps the returned `Diagnostics` until the last event. A second installation fails. Tests can use `subscriber(writer)` under a scoped tracing dispatcher.

One dedicated thread writes JSON lines to stderr. Producers never wait for the sink. The queue holds 256 lines of up to 4 KiB each. Larger events and arrivals at a full queue are dropped whole. Keep stderr drained to retain diagnostics, including startup and shutdown events. A write failure never changes the HTTP response or process outcome.

The JSON formatter submits each complete event, including its newline, in a single buffer. `LineWriter` applies the byte limit and queue admission to that buffer. Recheck this assumption when changing formatters.

After emitting the final event, the runner calls `Diagnostics::shutdown` with the absolute cleanup deadline. The global subscriber holds a weak reference to the sender so the worker can drain the queue and exit once `Diagnostics` and all active writers release their strong references.

The cleanup budget starts when the runtime's server block returns, including when setup inside that block fails before serving begins. Without a shutdown signal, the runner has up to `cleanup_ms`. After a signal, cleanup ends at the earlier of that deadline and `withdraw_ms + drain_ms + cleanup_ms` from the signal. Time spent beyond the drain deadline reduces the remaining cleanup time.

The runner reserves the last 10% of the remaining time, up to 20 ms, for local logs. If startup fails before the runner enters the server block, diagnostics gets up to 100 ms after the failure event. A blocked write can outlive that wait. Process exit ends the worker and any remaining lines can be lost.

The `stopped` event reports `accept_failed` when the loopback address lookup fails or when draining completes after a terminal accept error. If draining times out after an accept error, the outcome is `drain_timeout`. Both paths retain the initiating `io_error_kind`. Its value is the Rust debug name of the I/O error category and can change with the toolchain. Use `outcome` for stable queries.

Use fixed service names, outcome codes and route templates. Before configuration loads, `startup_failed` accepts a stable failure class and an optional known field name. Never pass an input value, path, parser message or panic payload. The subscriber accepts only the `telemetry` and `service` targets. Service authors own every field and message they emit, including fields on nested spans. Use native events such as `tracing::info!(target: "service", outcome = "accepted")`. The formatter does no content scrubbing.

The runner constructs `Telemetry::local` or `Telemetry::otlp` and applies `observe` to the assembled Axum router after mounting the gate and fallbacks. The gate marks admission failures on the response so an application returning 503 remains distinguishable. A response event measures time through response creation. It does not confirm delivery. Its root span includes the matched route template when Axum supplies one. Unknown methods collapse to `_OTHER`.

Only a single W3C `traceparent` enters propagation. The boundary checks field widths and canonical encoding before SDK extraction because the SDK also accepts shorter hexadecimal fields. It rejects extensions on version `00` headers. For other versions, it strips the extension and retains the separating hyphen. This keeps the SDK's whitespace trim from turning a malformed flags field such as `1 ` into a valid hexadecimal value. Missing or invalid parents start new traces. Each request gets a fresh server span. External baggage and trace state stay out of the context.

HTTP metrics may use the service identity, method, route template, status and bounded outcome. Duration is a measurement. Keep trace and span IDs in logs and traces only.

## Optional OTLP export

Forward the `otlp` feature to `http-api/otlp` in the executable. Append the following table to its configuration only when export is wanted.

```toml
[telemetry.otlp]
endpoint = "https://collector.example.invalid:4318"
ca_file = "/run/nilshift/collector-ca.pem"
export_timeout_ms = 500
```

Provide an HTTPS origin and a PEM bundle of current CA certificates up to 64 KiB. Startup checks the original endpoint spelling because URL parsing can discard embedded tabs and origin serialization omits the path and query. Only the supplied roots are trusted. The client uses TLS 1.3, verifies the server name and disables proxies and redirects.

The [TLS loader](../tls/README.md#client-trust) requires complete, matching PEM boundaries. A leaf certificate, a non-certificate section or a damaged certificate rejects the entire collector bundle. A CA with key usage restrictions must permit certificate signing.

OTLP/HTTP JSON goes to `/v1/traces` and `/v1/metrics`. The SDK merges environment headers into outgoing requests, so the HTTP adapter clears them before forwarding the JSON request. The SDK's `BatchSpanProcessor` and `PeriodicReader` drive exports on their own threads, so the adapter schedules async reqwest calls on the service's Tokio runtime. The runner sets the service name explicitly. Without the table, OTEL environment variables cannot enable export.

The batch processor queues 256 spans, exports up to 64 at once and drops excess spans. Metrics aggregate separately. The duration histogram records seconds through response creation. The failure counter includes 4xx and 5xx responses, with `outcome=admission_rejected` for capacity and withdrawal refusals. Each send has a timeout and no OTLP retries. Loss or delay at the collector leaves admission and readiness unchanged.

The OTLP SDK accepts any 2xx status and can return success when the collector reports rejected items. The HTTP adapter requires HTTP 200 and a JSON object. Within the optional `partialSuccess` object, the adapter reads `rejectedSpans` for traces or `rejectedDataPoints` for metrics as an unsigned integer or a string that parses as one. A positive count fails the send with `partial_success`. Zero is accepted, as are omitted or `null` values for `partialSuccess` or the count. The adapter reports `http_status` for non-2xx responses and `invalid_response` for other 2xx statuses or malformed bodies.

Check `export_failed` for individual send failures, including final batches. The event names the signal and a bounded reason (`transport`, `deadline`, `http_status`, `invalid_response` or `partial_success`). The `deadline` reason means the shared cleanup cutoff prevented a send or ended its wait. The HTTP client's own timeout counts as `transport`. Collector messages and response bodies stay out of service logs. A collector can reject a trace batch even when the SDK returns success from its shutdown call.

Both SDK shutdown calls run concurrently on blocking threads. They share the time before the local log reserve with runtime shutdown. The SDK metric reader also caps its own shutdown wait at five seconds. The adapter stops starting sends at the shared cutoff even when a caller keeps the runtime alive. A send already in progress can outlive that wait.

An incomplete SDK shutdown emits one `export_shutdown_incomplete` warning. Its `reason` field is `deadline` when the shared wait expires. Otherwise `traces_failed`, `metrics_failed` or `both_failed` identifies which shutdown calls or task joins failed. A clean shutdown cannot prove delivery.
