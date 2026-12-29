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
- **Parity** Qualify the Rust queue for caller-owned enqueue, migration and runtime isolation, leadership, stale-attempt protection and retention. Unmet conditions block adoption.
- **Verify** Run the checks below with real roles. A rescued job must survive a late result from its old worker. Check deletion authority separately from leadership.
- **Go** [`jobs/enqueue/client.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/jobs/enqueue/client.go),
  `jobs/migrate/privileges.go`, `jobs/client.go`, `jobs/migrate/schema.sql`
- **Tests** [`tests/messaging/database/database_test.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/tests/messaging/database/database_test.go),
  `tests/compatibility/messaging/river_test.go`,
  `tests/integration/invitations/integration/recovery_test.go`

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
- **Go** [`jobs/enqueue/client.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/jobs/enqueue/client.go),
  `jobs/migrate/enqueue_app.sql`, `jobs/enqueue/errors.go`
- **Tests** [`jobs/enqueue/client_test.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/jobs/enqueue/client_test.go),
  `tests/adoption/protected_write_test.go`

#### W4C · T1 · execution

- **After** W4A
- **Parity** At startup verify every retained kind and queue, including aliases. Limit leadership to complete registries. Distinguish cancellation, deferral, failure and uncertainty.
- **Verify** Rescue a job between dispatch and completion. Attempt A cannot overwrite a decision by B. Exercise leader loss and mismatched retained rows at restart.
- **Go** [`jobs/client.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/jobs/client.go),
  `jobs/registry.go`, `jobs/attempt.go`, `jobs/internal/telemetry/telemetry.go`
- **Tests** [`jobs/client_test.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/jobs/client_test.go),
  `jobs/attempt_test.go`, `jobs/internal/telemetry/telemetry_test.go`, `jobs/startup_test.go`

#### W4D · T2 · queue migration

- **After** W4A
- **Parity** Retain one session for queue migrations and service grants. Verify runtime queue rights and protection from stale attempt updates. Exclude queue DDL and configuration from the plain database profile.
- **Verify** Interrupt between queue and service upgrades. A successor resumes under a new lock. Repeat on unchanged schema and with revoked privileges.
- **Go** [`jobs/migrate/river.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/jobs/migrate/river.go),
  `jobs/migrate/schema.sql`, `jobs/migrate/privileges.go`, `jobs/privileges/verify.go`
- **Tests** [`jobs/migrate/river_test.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/jobs/migrate/river_test.go),
  `tests/messaging/database/migration_test.go`, `jobs/privileges/verify_test.go`

#### W4E · T2 · worker runner

- **After** W4C, W4D
- **Parity** Compose pool, per-handler access, claims, drain and telemetry. Respect borrowed resource ownership. Require users to finish before cleanup and give queue cleanup its own bounded budget.
- **Verify** Stop during startup and active work. Confirm no new claims, recovery of the previous attempt and failure on drain expiry. Verify exporter and pool shutdown order.
- **Go** [`worker/worker.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/worker/worker.go),
  `jobs/command.go`, `jobs/runner.go`, `jobs/diagnostics.go`
- **Tests** [`worker/worker_test.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/worker/worker_test.go),
  `jobs/command_test.go`, `tests/integration/jobs/startup_test.go`

#### W4F · T2 · transactional handoff

- **After** W3F, W4B, W4D
- **Parity** Attach the transactional producer without a worker runtime. Enqueue only for the winning change. Keep direct transactions available. Preserve trace metadata through admission and recovery.
- **Verify** Race identical commands, lose a reply and replay. Count one change, one receipt and one original job. Enqueue failure rolls back all three.
- **Go** [`jobs/enqueue/client.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/jobs/enqueue/client.go),
  `idempotency/command/command.go`, `jobs/producer/attach.go`
- **Tests** [`jobs/producer/attach_test.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/jobs/producer/attach_test.go),
  `tests/adoption/protected_write_test.go`,
  `tests/integration/invitations/integration/recovery_test.go`

#### W4G · T1 and T2 · operator pruning

- **After** W4C
- **Parity** Disable automatic expiry for completed, cancelled and discarded jobs on every leader. Restrict explicit completed-job cleanup to an approved queue, kind, cutoff, deadline and batch under operator authority.
- **Verify** Preview then prune under separate privileges. Preserve other scopes, cancelled and exhausted work. Show that workers retain leadership rights without general deletion authority.
- **Go** [`jobs/prune.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/jobs/prune.go),
  `jobs/registry.go`, `deploy/sql/river_backlog.sql`, `jobs/prune_command.go`
- **Tests** [`jobs/client_test.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/jobs/client_test.go),
  `jobs/prune_test.go`, `jobs/prune_command_test.go`,
  `tests/messaging/orders/integration/expiryworker/prune_test.go`

#### W4I · T1 · delayed and periodic work

- **After** W4C
- **Parity** Match delayed and periodic registration on every eligible leader, including run-on-start behavior. Product code owns due periods, revision checks and catch-up decisions.
- **Verify** Transfer leadership with pending scheduled work. Show scheduling continues, retained aliases resolve and a stale deadline cannot override newer state.
- **Go** [`jobs/registry.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/jobs/registry.go),
  `docs/architecture/messaging.md`
- **Tests** [`jobs/client_test.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/jobs/client_test.go),
  `tests/integration/payments/integration/periodic_test.go`

#### W4J · T2 · worker readiness

- **After** W4E
- **Parity** Keep readiness independent of probe transport. Require a live handler, started queue client or open subscriber iterator and current access. Bind optional diagnostics before intake and withdraw before drain.
- **Verify** Test late startup, access loss, handler exit and bind failure. A probe cannot claim, ACK or publish. Confirm a worker without HTTP omits the listener.
- **Go** [`worker/readiness.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/worker/readiness.go),
  `workerhttp/local.go`
- **Tests** [`worker/readiness_test.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/worker/readiness_test.go),
  `workerhttp/local_test.go`, `tests/integration/jobs/readiness_test.go`

#### W4K · T2 · short local attempts

- **After** W4C, W4D
- **Parity** For local effects commit mutation and current attempt completion in one transaction. Keep external effects outside. Release the session before resolving a lost acknowledgement.
- **Verify** Fail the mutation, lose the commit reply and rescue a competing attempt. Release the session before bounded confirmation. Require both the completed attempt and its durable effect, otherwise preserve uncertainty.
- **Go** [`jobs/local.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/jobs/local.go),
  `jobs/attempt.go`
- **Tests** [`tests/integration/jobs/composition_test.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/tests/integration/jobs/composition_test.go),
  `tests/messaging/database/database_test.go`

#### W4H · Integration · recovery and packaging

- **After** W2I, W4E, W4F, W4G, W4I, W4J, W4K
- **Parity** Match retained jobs to business decisions across live overlap, restart and rollback. Ensure queue-only processes need no HTTP server, broker or provider.
- **Verify** Run old readers on new writes and new readers on old jobs. Detect a completed job with the wrong effect. Reconcile from receipts before retrying or enabling incompatible writers.
- **Go** [`jobs/jobstest/jobstest.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/jobs/jobstest/jobstest.go)
- **Tests** [`tests/compatibility/messaging/river_test.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/tests/compatibility/messaging/river_test.go),
  `tests/integration/jobs/diagnostics_test.go`, `tests/messaging/database/database_test.go`,
  `tests/integration/jobs/compatibility_test.go`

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
- **Parity** Support finite HTTP/1.1 and HTTP/2 requests to one verified authority. Bound reads, setup and stalled writes. Explicit roots freeze at load, system trust follows the host. Disable redirects, ambient proxies and automatic body recreation.
- **Verify** Check truncation, oversized headers, protocol switches and blocked multiplexed writes. Count sends after recovery. Keep provider outcomes uncertain after disconnect.
- **Go** [`httpclient/client.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/httpclient/client.go),
  `endpoint/endpoint.go`
- **Tests** [`httpclient/client_test.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/httpclient/client_test.go),
  `httpclient/transport_test.go`, `httpclient/replay_test.go`,
  `tests/contract/httpclient_test.go`

### W5K · T2 · managed provider endpoint

- **After** W1G, W5G
- **Parity** Attach one configured endpoint to process lifetime. Return status and bytes together only after complete bounded consumption. Leave routes, credentials, partial evidence and response meaning to adapters.
- **Verify** Cancel during read. Fail attachment and release the client. Verify direct and SDK requests use the same authority and transport policy.
- **Go** [`providerhttp/provider.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/providerhttp/provider.go)
- **Tests** [`providerhttp/provider_test.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/providerhttp/provider_test.go),
  `tests/contract/httpclient_test.go`

### W5H · T1 · messages and templates

- **After** W2B
- **Parity** Preserve sender, recipient and receipt validation, stable template version and inputs, safe text and HTML rendering, combined size bounds and public failure categories.
- **Verify** Reject invalid headers, missing versions, unsafe or oversized output. Re-render retries deterministically and expose only a bounded failure reason.
- **Go** [`mail/mail.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/mail/mail.go),
  `mail/template/template.go`, `mail/internal/reason/reason.go`
- **Tests** [`mail/mail_test.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/mail/mail_test.go),
  `mail/template/template_test.go`, `mail/internal/reason/reason_test.go`

### W5A · T1 · Resend adapter

- **After** W5G, W5H
- **Parity** Match Resend API delivery identity, valid provider receipt, conflict, in-progress, rate, daily and monthly limits. Keep identical inputs within the provider key window.
- **Verify** Use a controlled endpoint. Drop an acceptance reply, vary inputs, truncate the response and inspect the evidence actually available to the adapter. Record live-provider limits separately.
- **Go** [`mail/resend/client.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/mail/resend/client.go),
  `mail/resend/limits.go`
- **Tests** [`mail/resend/client_test.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/mail/resend/client_test.go),
  `mail/resend/limits_test.go`, `tests/contract/httpclient_test.go`

### W5I · T1 · SMTP adapter

- **After** W5H
- **Parity** Support verified implicit TLS and mandatory STARTTLS. Use stable Message-ID for correlation. SMTP offers no general deduplication guarantee.
- **Verify** Reject downgrade. Lose the final reply after relay acceptance. Preserve ambiguity and require explicit product policy for duplicate risk. Keep HTTP provider credentials optional.
- **Go** [`mail/smtp/client.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/mail/smtp/client.go),
  `mail/smtp/smtptest/server.go`, `docs/operations/README.md`
- **Tests** [`mail/smtp/client_test.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/mail/smtp/client_test.go)

### W5B · T1 · delivery evidence

- **After** W2G, W2E
- **Parity** Bind stable source, delivery identity, template version, expiry and job. Final results can outlive jobs. Pending work needs a runnable job. Keep the public acceptance view separate from private evidence.
- **Verify** Recheck access before lookup. Test parked and missing jobs, duplicate source keys, stale attempts and unknown provider acceptance.
- **Go** [`mail/enqueue/schema.sql`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/mail/enqueue/schema.sql),
  `mail/enqueue/enqueue.go`, `mail/worker/prepare.go`, `mail/state/acceptance.sql`,
  `mail/state/current.go`
- **Tests** [`mail/enqueue/enqueue_test.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/mail/enqueue/enqueue_test.go),
  `mail/worker/deadline_test.go`, `mail/state/current_test.go`

### W5J · T2 · mail migration profiles

- **After** W4D, W5B
- **Parity** Select the local app-producer or subscriber-producer grant profile. Install schema snapshots and verify both producer and worker rights on every run.
- **Verify** Run migrations twice, revoke individual rights and test actual operations. A completion-only worker cannot create deliveries. A selected subscriber can enqueue its required follow-up.
- **Go** [`mail/migrate/migrate.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/mail/migrate/migrate.go),
  `mail/migrate/privileges.go`, `mail/enqueue/enqueue_app.sql`,
  `mail/enqueue/enqueue_worker.sql`, `mail/migrate/schema.go`
- **Tests** [`mail/migrate/migrate_test.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/mail/migrate/migrate_test.go),
  `tests/messaging/database/migration_test.go`

### W5C · T2 · producer workflow

- **After** W4F, W5B, W5J
- **Parity** Register producer access checks and cleanup. Commit delivery and job with the winning mutation. Distinguish request recovery from an explicitly authorized new send.
- **Verify** Replay creates no delivery. A new approved intent gets a distinct identity. Failed enqueue rolls back everything. Provider outage leaves replay available.
- **Go** [`mailjob/attach.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/mailjob/attach.go),
  `mail/enqueue/enqueue.go`
- **Tests** [`mailjob/attach_test.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/mailjob/attach_test.go),
  `tests/adoption/invitations_delivery_test.go`

### W5D · T2 · delivery worker

- **After** W4E, W5A, W5B, W5J
- **Parity** Prepare under authorization, then send outside SQL within the earliest source, transport and delivery deadline. Ordinary Resend counts queue time from creation. Preserve confirmed acceptance during shutdown.
- **Verify** Block the provider and inspect database leases. Rescue an attempt before refusal, cancellation or late acceptance. Preserve evidence without repeating a confirmed submission.
- **Go** [`mail/worker/worker.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/mail/worker/worker.go),
  `mail/worker/prepare.go`, `mail/resendworker/worker.go`, `mail/worker/errors.go`,
  `mail/worker/startup.go`, `mail/worker/delivery.go`, `mail/worker/retry.go`
- **Tests** [`mail/worker/worker_test.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/mail/worker/worker_test.go),
  `mail/worker/deadline_test.go`, `mail/resendworker/worker_test.go`

### W5L · T2 · SMTP sender

- **After** W5I, W5B, W5J, W4E
- **Parity** Assemble a local SMTP worker independently of Resend. Check eligibility and expiry again after setup. Preserve mandatory encryption and explicit duplicate risk.
- **Verify** Delay handshake until expiry, refuse downgrade, require SMTPUTF8 where needed and cut the final reply after acceptance. Never switch transports on uncertainty.
- **Go** [`mail/smtpworker/command.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/mail/smtpworker/command.go)
- **Tests** [`mail/smtpworker/command_test.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/mail/smtpworker/command_test.go),
  `mail/smtp/client_test.go`

### W5E · T2 · provider deferral and recovery

- **After** W5D
- **Parity** Record a failure against the current attempt before requesting a queue delay. Preserve the retry budget on successful qualifying deferral. Honor reset and longer provider delay, waking at expiry if sooner.
- **Verify** Interrupt between recording and rescheduling. Test stale attempts, unknown limits, positive Retry-After and a response crossing reset. Inspect job and delivery before any early retry. No manual quota-resume API.
- **Go** [`deploy/sql/mail_backlog.sql`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/deploy/sql/mail_backlog.sql),
  `docs/operations/README.md`, `mail/worker/retry.go`
- **Tests** [`tests/integration/invitations/integration/mail_signals_test.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/tests/integration/invitations/integration/mail_signals_test.go),
  `mail/worker/deadline_test.go`

### W5F · Integration · operating contract

- **After** W3H, W4H, W5C, W5E, W5L
- **Parity** Check credentials, pending age, expiry and actual job state. Document provider-specific manual recovery and rollout with pending deliveries.
- **Verify** Distinguish unreadable backlog from zero and acceptance from recipient arrival. Prove ordinary mail works without webhook intake, broker or provider read credentials.
- **Go** [`deploy/observability/prometheus-rules-test.yaml`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/deploy/observability/prometheus-rules-test.yaml)
- **Tests** [`tests/adoption/invitations_delivery_test.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/tests/adoption/invitations_delivery_test.go),
  `tests/adoption/event_mail_adoption_test.go`, `tests/contract/operations_signals_test.go`,
  `tests/integration/invitations/integration/delivery_test.go`

**Handoff.** The product owns recipient, template, quota, cancellation,
eligibility and whether a second send is permitted. The platform owns
transport, stable references, persistence and recovery mechanics. A
provider accepting a message cannot establish recipient delivery.
