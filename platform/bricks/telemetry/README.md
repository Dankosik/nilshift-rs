# Local diagnostics

The process calls `install()` once. It writes JSON lines directly to stderr. Keep that stream drained. There is no local worker or shutdown queue. A second installation fails. Tests can use `subscriber(writer)` under a scoped tracing dispatcher.

Use fixed service names, outcome codes and route templates. Before configuration loads, `startup_failed` accepts a stable failure class and an optional known field name. Never pass an input value, path, parser message or panic payload. The subscriber accepts only the `telemetry` and `service` targets. Service authors own every field and message they emit, including fields on nested spans. Use native events such as `tracing::info!(target: "service", outcome = "accepted")`. The formatter does no content scrubbing.

Apply `observe` to the assembled Axum router after mounting the gate and fallbacks. The gate marks admission failures on the response so an application returning 503 remains distinguishable. A response event measures time through response creation. It does not confirm delivery. Its root span includes the matched route template when Axum supplies one. Unknown methods collapse to `_OTHER`.

Only a single W3C `traceparent` enters propagation. The boundary checks field widths and canonical encoding before SDK extraction because the SDK also accepts shorter hexadecimal fields. Missing or invalid parents start new traces. Each request gets a fresh server span. External baggage and trace state stay out of the context.

HTTP metrics may use the service identity, method, route template, status and bounded outcome. Duration is a measurement. Keep trace and span IDs in logs and traces only.
