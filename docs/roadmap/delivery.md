# Durable local work and external effects

[Roadmap and assignment rules](../roadmap.md) · [Core tasks](core.md) ·
[Independent services](independent.md)

[Go paths and ADRs](../roadmap.md#go-reference) use the pinned revision.
Short paths start at `internal/platform/`. Paths under `tests/`, `docs/`,
`examples/`, `deploy/`, `build/` and `dev/` start at the Go repository root.

## W4 Local jobs

**Promise.** One local commit records both the decision and the work owed.
A new worker can recover interrupted attempts. A producer needs neither
worker privileges nor a broker. Job completion alone proves no remote effect.

### Choose the queue before depending on it

#### W4A · T1 · queue qualification

- **After** W2G
- **Parity** Qualify River against the same transactional handoff, role isolation, leader and retention requirements as Go. Record dependency or distribution blockers.
- **Verify** Run the decision checks below with the selected version and real roles. A failed requirement keeps adoption open.
- **Go** [`jobs/enqueue/client.go`](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/internal/platform/jobs/enqueue/client.go),
  `jobs/migrate/privileges.go`, `jobs/client.go`
- **Tests** [`tests/messaging/database/database_test.go`](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/tests/messaging/database/database_test.go),
  `tests/compatibility/messaging/river_test.go`

Start with River, the conditional candidate in [ADR 006](../decisions/006-delivery.md). Re-run the
[Phase 0 findings](../../probes/README.md) against the intended version
and roles. Record the decision with the evidence below.

| Question | Required evidence |
| --- | --- |
| Can it participate in a native transaction? | Enqueue on a borrowed SQLx transaction. Roll back the caller. Observe no job from another session |
| Can the producer hold the intended authority? | Inspect actual statements and grants. Phase 0 required job-table reads and permission to update job kind. Explicitly decide whether that authority fits the service boundary |
| Can schema and runtime stay separate? | Stop on migration session loss. Inspect independently linked producer, migrator and worker. Show runtime roles lack DDL and privileged maintenance |
| Can operators retain unresolved work? | Run leadership handover with mixed retained kinds. Demonstrate a complete eligible leader, recovery after death and preservation of cancelled and exhausted work |
| Can the selected dependency ship? | Record the intended distribution, applicable notices and source availability. Resolve open distribution questions before shipping the selected artifacts |

If a mandatory condition fails, compare a maintained alternative using the
same cases. Keep queue-dependent tasks blocked until a candidate passes.
Do not grow a local scheduler or maintain two production paths. W3 and
provider qualification can continue independently.

### Build and compose

#### W4B · T1 · producer

- **After** W4A, W2E
- **Parity** Insert versioned work on a borrowed transaction. Preserve trace metadata without overwriting existing fields. Distinguish job, attempt and business identities.
- **Verify** Deny enqueue under a real role. Neither change nor job survives. With valid grants both share one transaction.
- **Go** [`jobs/enqueue/client.go`](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/internal/platform/jobs/enqueue/client.go),
  `jobs/migrate/enqueue_app.sql`, `jobs/enqueue/errors.go`
- **Tests** [`jobs/enqueue/client_test.go`](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/internal/platform/jobs/enqueue/client_test.go),
  `tests/adoption/invitations_enqueue_test.go`

#### W4C · T1 · execution

- **After** W4A
- **Parity** Bound claims and attempts. Register retained kinds and aliases. Separate leadership eligibility from execution. Distinguish cooperative stop, deferral, cancellation, failure and unknown outcome.
- **Verify** Kill a worker. Inspect successor recovery and telemetry. A partial registry cannot lead. Loss of all eligible leaders is visible.
- **Go** [`jobs/client.go`](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/internal/platform/jobs/client.go),
  `jobs/registry.go`, `jobs/attempt.go`, `jobs/internal/telemetry/telemetry.go`
- **Tests** [`jobs/client_test.go`](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/internal/platform/jobs/client_test.go),
  `jobs/attempt_test.go`, `jobs/internal/telemetry/telemetry_test.go`

#### W4D · T2 · queue migration

- **After** W4A
- **Parity** Run queue upgrades with the dependency ledger under the service lock. Verify selected producer and worker grants. Keep the plain database profile unchanged.
- **Verify** Interrupt between queue and service upgrades. A successor resumes under a new lock. Repeat on unchanged schema and with revoked privileges.
- **Go** [`jobs/migrate/river.go`](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/internal/platform/jobs/migrate/river.go),
  `jobs/migrate/schema.sql`, `jobs/migrate/privileges.go`
- **Tests** [`jobs/migrate/river_test.go`](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/internal/platform/jobs/migrate/river_test.go),
  `tests/messaging/database/migration_test.go`

#### W4E · T2 · worker runner

- **After** W4C, W4D
- **Parity** Compose pool, role checks, claim limits, leadership, signals, bounded drain, telemetry and cleanup. Keep execution usable without an HTTP listener.
- **Verify** Stop during startup and active work. Confirm no new claims, recovery of the previous attempt and failure on drain expiry. Verify exporter and pool shutdown order.
- **Go** [`worker/worker.go`](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/internal/platform/worker/worker.go),
  `jobs/command.go`
- **Tests** [`worker/worker_test.go`](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/internal/platform/worker/worker_test.go),
  `jobs/command_test.go`, `tests/integration/jobs/startup_test.go`

#### W4F · T2 · transactional handoff

- **After** W3F, W4B, W4D
- **Parity** Attach enqueue to the winning command and preserve direct transaction use. Never enqueue on replay. Keep provider clients outside the producer.
- **Verify** Race identical commands, lose a reply and replay. Count one change, one receipt and one original job. Enqueue failure rolls back all three.
- **Go** [`jobs/enqueue/client.go`](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/internal/platform/jobs/enqueue/client.go),
  `idempotency/command/command.go`
- **Tests** [`tests/adoption/invitations_enqueue_test.go`](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/tests/adoption/invitations_enqueue_test.go),
  `tests/adoption/invitations_recovery_test.go`

#### W4G · T1 · retention and repair

- **After** W4C
- **Parity** Retain completed jobs by default. Schema-wide expiry requires every kind, alias and maintenance-only kind. Limit selective cleanup to an exact queue, kind, cutoff and bounded batch.
- **Verify** Preview then prune with mixed kinds and concurrent recovery. Preserve held, cancelled and exhausted work. Reject incomplete approval.
- **Go** [`jobs/prune.go`](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/internal/platform/jobs/prune.go),
  `jobs/registry.go`, `deploy/sql/river_backlog.sql`
- **Tests** [`jobs/client_test.go`](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/internal/platform/jobs/client_test.go),
  `jobs/prune_test.go`, `tests/integration/jobs/cleaner_test.go`, `jobs/cleaner_test.go`

#### W4I · T1 · delayed and periodic work

- **After** W4C
- **Parity** Match delayed and periodic registration on every eligible leader, including run-on-start behavior. Product code owns due periods, revision checks and catch-up decisions.
- **Verify** Transfer leadership with pending scheduled work. Show scheduling continues, retained aliases resolve and a stale deadline cannot override newer state.
- **Go** [`jobs/registry.go`](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/internal/platform/jobs/registry.go),
  `docs/architecture/messaging.md`
- **Tests** [`jobs/client_test.go`](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/internal/platform/jobs/client_test.go),
  `examples/payments/integration/periodic_test.go`

#### W4H · Integration · recovery and packaging

- **After** W2I, W4E, W4F, W4G, W4I
- **Parity** Verify separate producer, worker and migrator profiles. Preserve historical kinds, recovery rights and visibility into exhausted work through upgrades.
- **Verify** Exercise death, restart and rollback with retained rows. Inspect binaries and actual grants. Run locally without broker or external provider.
- **Go** [`jobs/jobstest/jobstest.go`](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/internal/platform/jobs/jobstest/jobstest.go)
- **Tests** [`tests/compatibility/messaging/river_test.go`](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/tests/compatibility/messaging/river_test.go),
  `tests/integration/jobs/diagnostics_test.go`, `tests/messaging/database/database_test.go`

W4B, W4C and W4D can proceed independently once qualified and their
prerequisites hold. W4G owns maintenance policy mechanics. W4C owns claims
and leadership. Keep SQL migration changes with W4D.

**Handoff.** Services choose payload meaning, job kinds, deadlines, retry
eligibility, retention and manual repair authority. The platform handles
atomic insertion, worker lifetime, observable attempts and safe cleanup.

## W5 External effects

**Promise.** Persist one obligation before contacting a provider. If the
reply disappears, the operator can tell what is known, what remains owed
and which action is safe. Resend and SMTP are separate selectable
profiles. Keep their evidence and retry rules distinct. W5G and W5H can
start after W2B. W5B can proceed separately. W5A and W5I need no queue.

### W5G · T1 · finite outbound HTTPS

- **After** W2B
- **Parity** Share a standard HTTP/1.1 and HTTP/2 client per configured HTTPS origin and trust snapshot. Enforce destination, no redirects or ambient proxies, separate header and body limits, cancellation through reads and idle cleanup. Keep issuer and OTLP policies independent.
- **Verify** Exercise direct and SDK calls with slow, truncated and oversized replies. Count network sends after connection loss. Prevent automatic body recreation and document residual protocol retries.
- **Go** [`httpclient/client.go`](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/internal/platform/httpclient/client.go),
  `endpoint/endpoint.go`
- **Tests** [`httpclient/client_test.go`](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/internal/platform/httpclient/client_test.go),
  `httpclient/transport_test.go`, `httpclient/replay_test.go`,
  `tests/contract/httpclient_test.go`

### W5H · T1 · messages and templates

- **After** W2B
- **Parity** Preserve sender, recipient and receipt validation, stable template version and inputs, safe text and HTML rendering, combined size bounds and public failure categories.
- **Verify** Reject invalid headers, missing versions, unsafe or oversized output. Re-render retries deterministically and expose only a bounded failure reason.
- **Go** [`mail/mail.go`](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/internal/platform/mail/mail.go),
  `mail/template/template.go`, `mail/internal/reason/reason.go`
- **Tests** [`mail/mail_test.go`](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/internal/platform/mail/mail_test.go),
  `mail/template/template_test.go`, `mail/internal/reason/reason_test.go`

### W5A · T1 · Resend adapter

- **After** W5G, W5H
- **Parity** Match Resend API delivery identity, valid provider receipt, conflict, in-progress, rate, daily and monthly limits. Keep identical inputs within the provider key window.
- **Verify** Use a controlled endpoint. Drop an acceptance reply, vary inputs, truncate the response and inspect the evidence actually available to the adapter. Record live-provider limits separately.
- **Go** [`mail/resend/client.go`](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/internal/platform/mail/resend/client.go),
  `mail/resend/limits.go`
- **Tests** [`mail/resend/client_test.go`](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/internal/platform/mail/resend/client_test.go),
  `mail/resend/limits_test.go`, `tests/contract/httpclient_test.go`

### W5I · T1 · SMTP adapter

- **After** W5H
- **Parity** Support verified implicit TLS and mandatory STARTTLS. Use stable Message-ID for correlation. SMTP offers no general deduplication guarantee.
- **Verify** Reject downgrade. Lose the final reply after relay acceptance. Preserve ambiguity and require explicit product policy for duplicate risk. Keep HTTP provider credentials optional.
- **Go** [`mail/smtp/client.go`](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/internal/platform/mail/smtp/client.go),
  `mail/smtp/smtptest/server.go`, `docs/operations/README.md`
- **Tests** [`mail/smtp/client_test.go`](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/internal/platform/mail/smtp/client_test.go)

### W5B · T1 · delivery evidence

- **After** W2G, W2E
- **Parity** Persist delivery identity, job link, deadline, attempts and provider evidence. Keep recipient details out of diagnostics. Distinguish acceptance from recipient delivery.
- **Verify** Compete for a delivery, reject stale completion and restart after dispatch. A pending record cannot prove the provider did nothing.
- **Go** [`mail/enqueue/schema.sql`](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/internal/platform/mail/enqueue/schema.sql),
  `mail/enqueue/enqueue.go`, `mail/worker/prepare.go`
- **Tests** [`mail/enqueue/enqueue_test.go`](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/internal/platform/mail/enqueue/enqueue_test.go),
  `mail/worker/deadline_test.go`

### W5J · T2 · mail migration profiles

- **After** W4D, W5B
- **Parity** Select the local app-producer or subscriber-producer grant profile. Install schema snapshots and verify both producer and worker rights on every run.
- **Verify** Run migrations twice, revoke individual rights and test actual operations. A completion-only worker cannot create deliveries. A selected subscriber can enqueue its required follow-up.
- **Go** [`mail/migrate/migrate.go`](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/internal/platform/mail/migrate/migrate.go),
  `mail/migrate/privileges.go`, `mail/enqueue/enqueue_app.sql`,
  `mail/enqueue/enqueue_worker.sql`
- **Tests** [`mail/migrate/migrate_test.go`](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/internal/platform/mail/migrate/migrate_test.go),
  `tests/messaging/database/migration_test.go`

### W5C · T2 · producer workflow

- **After** W4F, W5B, W5J
- **Parity** Register producer access checks and cleanup. Commit delivery and job with the winning mutation. Distinguish request recovery from an explicitly authorized new send.
- **Verify** Replay creates no delivery. A new approved intent gets a distinct identity. Failed enqueue rolls back everything. Provider outage leaves replay available.
- **Go** [`mailjob/attach.go`](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/internal/platform/mailjob/attach.go),
  `mail/enqueue/enqueue.go`
- **Tests** [`mailjob/attach_test.go`](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/internal/platform/mailjob/attach_test.go),
  `tests/adoption/invitations_delivery_test.go`, `tests/adoption/invitations_enqueue_test.go`

### W5D · T2 · delivery worker

- **After** W4E, W5A, W5B, W5J
- **Parity** Recheck eligibility and expiry, release SQL resources, send and reserve time to persist the outcome. Preserve failure attempts on qualified holds and respect explicit provider delays.
- **Verify** Block the provider and observe no open transaction. Kill after acceptance. Exercise quota reset, short delay, expiry, unconfirmed submission and preparation failure across restarts.
- **Go** [`mail/worker/worker.go`](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/internal/platform/mail/worker/worker.go),
  `mail/worker/prepare.go`, `mail/worker/quota.go`, `mail/resendworker/worker.go`,
  `mail/worker/errors.go`, `mail/worker/startup.go`
- **Tests** [`mail/worker/worker_test.go`](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/internal/platform/mail/worker/worker_test.go),
  `mail/worker/deadline_test.go`, `mail/resendworker/worker_test.go`

### W5E · T2 · reconciliation

- **After** W5D
- **Parity** Match transactional quota resume for the original scheduled job, delivery, expected attempt count and earliest allowed time. Reconcile uncertain acceptance under provider-specific guarantees.
- **Verify** Reject early, stale, expired or already resumed requests. Race operators and lose the commit reply. Inspect before repeating. Never infer safe resend from missing confirmation.
- **Go** [`mail/worker/quota.go`](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/internal/platform/mail/worker/quota.go),
  `mail/worker/backlog.go`, `deploy/sql/mail_backlog.sql`, `docs/operations/README.md`
- **Tests** [`mail/worker/backlog_test.go`](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/internal/platform/mail/worker/backlog_test.go),
  `examples/invitations/integration/mail_signals_test.go`

### W5F · Integration · operating contract

- **After** W3H, W4H, W5C, W5E, W5I
- **Parity** Check separate credentials, backlog age, attempt outcomes, quota and deadline alerts. Document provider-specific manual recovery and rollout with pending deliveries.
- **Verify** Verify both transports independently. Only the worker gets provider access. Distinguish unreadable backlog from zero, controlled endpoints from live acceptance and acceptance from receipt by a person.
- **Go** [`deploy/observability/prometheus-rules-test.yaml`](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/deploy/observability/prometheus-rules-test.yaml)
- **Tests** [`tests/adoption/invitations_delivery_test.go`](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/tests/adoption/invitations_delivery_test.go),
  `tests/adoption/event_mail_adoption_test.go`, `examples/booking/integration/mail_test.go`,
  `tests/contract/operations_signals_test.go`

**Handoff.** The product owns recipient, template, quota, cancellation,
eligibility and whether a second send is permitted. The platform owns
transport, stable references, persistence and recovery mechanics. A
provider accepting a message cannot establish recipient delivery.
