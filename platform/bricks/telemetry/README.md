# HTTP diagnostics

The process calls `install()` once. It writes JSON lines directly to stderr. Keep that stream drained. There is no local worker or shutdown queue. A second installation fails. Tests can use `subscriber(writer)` under a scoped tracing dispatcher.

Use fixed service names, outcome codes and route templates. Before configuration loads, `startup_failed` accepts a stable failure class and an optional known field name. Never pass an input value, path, parser message or panic payload. The subscriber accepts only the `telemetry` and `service` targets. Service authors own every field and message they emit, including fields on nested spans. Use native events such as `tracing::info!(target: "service", outcome = "accepted")`. The formatter does no content scrubbing.

The runner constructs `Telemetry::local` or `Telemetry::otlp` and applies `observe` to the assembled Axum router after mounting the gate and fallbacks. The gate marks admission failures on the response so an application returning 503 remains distinguishable. A response event measures time through response creation. It does not confirm delivery. Its root span includes the matched route template when Axum supplies one. Unknown methods collapse to `_OTHER`.

Only a single W3C `traceparent` enters propagation. The boundary checks field widths and canonical encoding before SDK extraction because the SDK also accepts shorter hexadecimal fields. Missing or invalid parents start new traces. Each request gets a fresh server span. External baggage and trace state stay out of the context.

HTTP metrics may use the service identity, method, route template, status and bounded outcome. Duration is a measurement. Keep trace and span IDs in logs and traces only.

## Optional OTLP export

Forward the `otlp` feature to `http-api/otlp` in the executable. Append the following table to its configuration only when export is wanted.

```toml
[telemetry.otlp]
endpoint = "https://collector.example.invalid:4318"
ca_file = "/run/nilshift/collector-ca.pem"
export_timeout_ms = 500
```

Provide an HTTPS origin and a PEM bundle of current CA certificates up to 64 KiB. Only those roots are trusted. The client uses TLS 1.3, verifies the server name and disables proxies and redirects. OTLP/HTTP JSON goes to `/v1/traces` and `/v1/metrics`. The SDK merges environment headers into outgoing requests, so the HTTP adapter clears them before passing the JSON request to the SDK's reqwest transport on the service runtime. The runner sets the service name explicitly. Without the table, OTEL environment variables cannot enable export.

The batch processor queues 256 spans, exports up to 64 at once and drops excess spans. Metrics aggregate separately. The duration histogram records seconds through response creation. The failure counter includes 4xx and 5xx responses, with `outcome=admission_rejected` for capacity and withdrawal refusals. Each send has a timeout and no OTLP retries. Loss or delay at the collector leaves admission and readiness unchanged.

Both SDK shutdown calls run on blocking threads. The runner waits until the shared cleanup deadline and gives the runtime only the remaining time. An incomplete shutdown can lose observations and emits `export_shutdown_incomplete`. A clean shutdown cannot prove delivery.
