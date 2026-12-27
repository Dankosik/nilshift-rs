# ADR 007 · Operating and releasing a service

**Accepted defaults.** Use Tokio for asynchronous work, typed configuration with Serde and TOML, Rustls with an explicitly chosen provider, structured tracing and optional OpenTelemetry export. Keep the service operable without a collector or optional cache.

## Startup and load

Reject incomplete configuration and unexpected fields before opening resources. Require verified transport and explicit trust for protected workloads. Keep plaintext fixtures on isolated loopback. Register cleanup when a resource opens. Undo partial startup in reverse order.

Liveness stays independent of request admission. Readiness reflects the service lifecycle and required dependencies, including access and trust checks. Keep instances in rotation during transient saturation so a full instance does not shift its entire share of traffic to its peers. Reject excess work at the admission gate. Bound concurrency and deadlines against the actual bottleneck. Reserve time to persist local outcomes before starting outbound calls. A downstream outage should not prevent a permitted local replay.

## Safe operation

Exclude secrets, personal data and request contents from diagnostics. Use bounded operation names and outcome codes for metrics. Monitor unresolved writes, oldest pending work, leader availability, quarantined records and failed delivery attempts. Telemetry failure cannot decide a business outcome.

Build a non-root Linux image for each executable with a locked toolchain and offline compilation after fetching dependencies. Start with glibc. A static target or alternate allocator needs a deployment requirement or measurements.

## Handoff and rollback

The backend supplies contracts, schemas, grants, image inputs, probes, signals and repair guidance. Infrastructure supplies hosting, identities, certificates, secrets, backups, monitoring and rollout.

Expand storage first. Release compatible readers, subscribers and maintenance leaders before writers. Retain decoders through the recovery window. Roll back only to a binary able to honor existing rows, jobs, receipts and events. Pause incompatible writes and repair forward otherwise.

[Decision register](README.md)
