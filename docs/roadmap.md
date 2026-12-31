# Tier 1 and Tier 2 platform roadmap

[ADR 008](decisions/008-go-parity.md) makes Go nilshift the canonical
platform reference. These 95 tasks describe the intended behavior. Code
and running processes establish which guarantees are available today.

**Next work.** Rust [Foundation](https://github.com/Dankosik/nilshift-rs/pull/1)
supplies the HTTP runner. [W2A–D](roadmap/core.md#first-parallel-assignments)
supply the first runtime and storage components for isolated tests. W1D,
W1E and W3B can proceed independently. W1G connects managed lifetimes to
the existing runner. W2E, W2G and W2K own supervised writes, the release
command and storage checks.
Keep the [Phase 0 findings](../probes/README.md) separate from shipping
capabilities. Rust product examples remain deferred.

## Go reference

[Go platform](https://github.com/Dankosik/nilshift/tree/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform) · [Assembly guide](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/docs/building-a-service.md) · [Release](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/docs/operations/release.md) · [Restore](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/docs/operations/restore.md)

Use commit `66c70edb07c8420c98d508d651708c6d6256e720`. Each task links its starting
source and test at this revision. Short paths start at `internal/platform/`.
Paths under `tests/`, `dev/`, `build/`, `deploy/`, `docs/` and `examples/`
start at the Go repository root. Read the applicable decisions below,
then follow the named files to a real caller and its failure cases.
Use the pinned links or `git show <revision>:<path>` in a Go checkout.
Check the relevant changes since that revision before implementing.

| Go ADR | Decision to preserve | Rust tasks |
| --- | --- | --- |
| [001](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/docs/decisions/001-stdlib-foundation.md) | Layer direction and standard application boundaries | All waves |
| [003](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/docs/decisions/003-distribution.md) | Source ownership, independent copies and dependency selection | W1C, W1F, W2I, W4H |
| [004](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/docs/decisions/004-contracts.md) | Contract generation, authorization, delegation and recovery | W3, W6, W7A, W7D–F, W8–W9 |
| [005](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/docs/decisions/005-delivery-profile.md) | Local jobs, publication, consumption, retention and repair | W4, W5, W6G–N, W6R, W7K–L, W8–W9 |
| [006](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/docs/decisions/006-observability.md) | Diagnostics, correlation, runtime signals and export | W1D, W1F and each operating profile |
| [007](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/docs/decisions/007-release.md) | Backend handoff, compatible rollout and restore | W2J, W3H, W4H, W5F, W6N, W8F, W9H |
| [008](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/docs/decisions/008-cache.md) | Optional, non-authoritative cache | W7B, W7G–H |
| [009](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/docs/decisions/009-repository.md) | Import isolation, test integrity and generation checks | W1F, W3I |
| [010](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/docs/decisions/010-build.md) | Parameterized non-root build and externalized inputs | W1C and each new executable |
| [011](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/docs/decisions/011-postgres.md) | Roles, migrations and transactions | W2, W3C, W4D, W5J, W7–W9 |
| [012](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/docs/decisions/012-runtime.md) | Lifecycle, transport, budgets and outbound HTTP | W1, W2, W3A, W5G, W6A–B, W6O–Q |

### Changes since the first roadmap

The [previous baseline](https://github.com/Dankosik/nilshift/tree/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/internal/platform)
had a smaller assembly layer. Preserve the existing task IDs, including
W4G, W5E, W6G and W7C whose acceptance criteria changed. Use the current
cards when resuming older assignments.

| Decision | Consequence for the port |
| --- | --- |
| Processes own registration | Keep clients and transactional producers usable without runners. Select managed HTTP, database, reader, worker, subscriber or delegated RPC per executable |
| Storage checks have separate lifetimes | Check the session on connection, structural obligations at startup and current operations on readiness. Reserve strict grant and migration checks for release |
| River keeps all terminal states | W4G replaces automatic completed-job cleanup with scoped operator pruning. W4K verifies the current attempt and local effect together |
| Mail deferral and signed recovery differ | W5E records the result before requesting delay. W8 adds verified intake and tracked delivery. Retire the earlier manual quota-resume plan |
| Events use a shared Protobuf envelope | W6G replaces the CloudEvents wire proposal. W6I–N preserve immutable bytes, route binding, consumer evidence and mixed-version decisions |
| Files use unique keys in a never-versioned bucket | W7C, W7I and W7J replace version-ID lookup with conditional creation, verified reads and recurring deletion of expired keys |
| Reusable workflows moved into the platform | W7 adds shared reads, pagination and exports. W8 and W9 cover webhook and settlement mechanics. Products keep authorization, pricing and business consequences |

### Go callers to trace

Most former examples now live under integration or adoption tests. Use
them to recover the real calling contract without adding Rust demo services.

| Tasks | Start at the consumer and follow the selected profile |
| --- | --- |
| W1 | [Minimal HTTP](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/examples/http/cmd/api/main.go) and [managed assembly](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/managedhttp/run.go) |
| W2–W3 | [Migration](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/examples/invitations/cmd/migrate/main.go), [checks](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/examples/invitations/access.go), [command](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/examples/invitations/invite.go) and [reader](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/tests/adoption/timetable_test.go) |
| W4–W5 | [Enqueue](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/tests/integration/invitations/jobs/producer/enqueue.go), [worker](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/tests/integration/invitations/jobs/cmd/worker/main.go) and [mail migrations](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/tests/integration/invitations/jobs/migrations.go) |
| W6 | [Portal](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/tests/integration/booking/rpc/portal/portal.go), [RPC owner](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/tests/integration/booking/rpc/server.go), [relay](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/tests/integration/invitations/events/worker/relay.go) and [subscriber](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/examples/audit/cmd/subscriber/main.go) |
| W7 | [Browser](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/tests/adoption/browser_test.go), [display](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/tests/integration/notes/internal/display/display.go), [files](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/tests/integration/attachments/internal/app/server.go), [pages](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/tests/integration/booking/internal/pages/reservations.go) and [exports](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/tests/adoption/testdata/shipping/statements.go) |
| W8 | [Signed receiver](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/tests/integration/invitations/jobs/webhooks/receiver/receiver.go) and [tracked delivery](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/tests/adoption/testdata/resenddelivery/rental.go) |
| W9 | [Payment API](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/tests/integration/payments/cmd/api/main.go), [relay](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/tests/integration/payments/events/cmd/relay/main.go) and [Stripe test profile](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/tests/adoption/testdata/striperental/rental_test.go) |

## Choose a wave

| Wave | Tier 1 · independent capabilities | Tier 2 · what a caller can reuse | Completion evidence |
| --- | --- | --- | --- |
| [W1 · Foundation](#w1-foundation) | Configuration, HTTP, server TLS, telemetry | Minimal and managed HTTP | Independent build, request and shutdown |
| [W2 · Runtime and storage](roadmap/core.md#w2-runtime-and-storage) | Resource lifetime, deadlines, PostgreSQL, migrations | Database API, restricted reader and one-shot migrator | Lost commit reply and session loss under real roles |
| [W3 · Protected commands](roadmap/core.md#w3-protected-commands) | Issuer trust, access tokens, receipts | Protected routes, API and command execution | One decision under contention, revoked access hides replay |
| [W4 · Local jobs](roadmap/delivery.md#w4-local-jobs) | Enqueue, execution, maintenance | Transactional handoff and worker runner | Kill a worker and recover the same obligation |
| [W5 · External effects](roadmap/delivery.md#w5-external-effects) | HTTPS client, Resend, SMTP, templates, evidence | Delivery and reconciliation | Distinguish lost acceptance, authorized retry and new work |
| [W6 · Independent services](roadmap/independent.md#w6-independent-services) | Peer trust, RPC, events, broker, durable records | Delegation, relay, subscriber, repair | Recover after lost acknowledgement and independent restore |
| [W7 · Optional capabilities](roadmap/independent.md#w7-optional-capabilities) | Browser, cursor, storage and cache | Shared reads, files, pages and exports | Verify authority again before disclosure and publication |
| [W8 · Signed notifications](roadmap/providers.md#w8-signed-notifications) | Signature and envelope verification | Receipt, job, review, gap recovery and tracked Resend | Conflicts survive replay and cannot repeat an effect |
| [W9 · Payment workflows](roadmap/providers.md#w9-payment-workflows) | Payment state, schema and test adapter | Acceptance, execution, inquiry, notices and optional relay | A lost confirmation cannot trigger another charge |

Use W2–W5 for one owner with local work. A protected API without jobs
can stop at W3. W6 separates RPC from messaging. Every platform capability
remains in scope even when a particular service omits it. W7E checks the
boundary between platform and product. Keep product schemas, business
rules and example applications out of these assignments.

## How to schedule work

Each task ID gives one assignable outcome. **After** lists delivery
prerequisites. A task may start when those results are available together.
For instance, W3C needs W2G to test its SQL under real roles. Its Tier 1
code never imports the Tier 2 migrator.
Wave numbers express priority. Tasks with independent inputs can overlap
across waves. Keep a single writer per shared file and use separate
worktrees for concurrent changes.

| When | Work that can proceed together |
| --- | --- |
| W1C baseline on main | W1D telemetry, W1E HTTP, W2A lifetime, W2B settings, W2C pool and W2D migrations. W3B can design bindings separately from HTTP body handling |
| W2A available | W2E needs W2C, W2F needs W1E and W2G needs W2B plus W2D. W1G can start with W2B. W2K pairs W2C and W2D. W1F can close portability checks while these converge |
| W2B available | W3A issuer transport, W5G provider transport and W5H messages can start separately. W7C can qualify storage independently |
| W2G available | W3C receipt storage and W4A queue qualification can use separate databases. W5B also needs W2E |
| W4A accepted | W4B enqueue with W2E, W4C execution and W4D queue migration. W4G and W4I follow W4C |
| W5H available | W5I SMTP can proceed while W5A integrates W5G. W5J needs only queue migration and delivery storage |
| W6 and W7 | Follow the separate RPC, event and optional profiles. W6G and W7D can start as early as W1C. W7G needs only W2A |
| W8 and W9 | W8A starts after W1E and W2B. W9A needs W4D and W9E needs W5G. Ordinary payment execution can proceed independently of signed notices and event publication |

**Integration ownership.** The integrator resolves shared workspace
versions, lockfiles, scripts, CI and guide navigation. Each task owns its
module, public tests, SQL and operating notes. Submit necessary manifest
changes with the task. Merge shared edits once against the integrated tree.
Group tasks into independently reviewable changes. IDs remain stable when
a new prerequisite appears later in the alphabet.

**Caller boundary.** Start from the Go caller's success, refusal and
recovery paths. Build the Tier 1 behavior first and exercise Tier 2 once
its inputs exist. Use test-only process targets and real dependency
boundaries. Keep fixtures and fault injection outside the platform.
A Go package can map to a Rust module, a library capability or a test.
Move product-specific decisions into the caller.

## W1 Foundation

### W1A · T1 · `config`, `web`, `tls`, `telemetry`

- **After** Phase 0
- **Parity** Retain strict settings, loopback isolation, independent server TLS and capped HTTP. Validate every local certificate and intended usage before serving. Keep TOML and native handlers.
- **Verify** Mix malformed and valid certificates, swap client and server identity usage and check failure before bind. Test missing and repeated fields, saturated admission and unread bodies.
- **Go** [`service/config.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/service/config.go),
  `service/tlskeypair/load.go`, `web/server.go`, `telemetry/telemetry.go`, `web/json.go`
- **Tests** [`service/config_test.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/service/config_test.go),
  `web/json_test.go`, `web/server_test.go`, `telemetry/telemetry_test.go`,
  `service/server_test.go`, `service/tlskeypair/load_test.go`,
  `tests/contract/tls_usage_test.go`

### W1B · T2 · `http-api`

- **After** W1A
- **Parity** Keep the smallest HTTP path usable without SQL, identity or exporter dependencies. Validate before mount and preserve one response owner through shutdown.
- **Verify** Exercise a real process. Refuse new work while draining admitted callers. Observe redacted startup failures and nonzero exit on drain expiry.
- **Go** [`httpapi/main.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/httpapi/main.go),
  `web/serve.go`, `examples/http/cmd/api/main.go`
- **Tests** [`httpapi/main_test.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/httpapi/main_test.go),
  `web/serve_test.go`, `tests/contract/standalone_test.go`,
  `internal/httpassembly/failure_test.go`

### W1C · Integration · merged Foundation baseline

- **After** W1B
- **Parity** Foundation landed in Rust PR #1. Use main through #8 for the independent copy, non-root builds, process checks and limits. Retain the split between minimal and export-enabled builds.
- **Verify** Reuse current artifact and adoption checks. A renamed product starts with only its profile settings. Count executed tests separately from process startup.
- **Go** [`build/Dockerfile`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/build/Dockerfile),
  `dev/smoke_image.sh`
- **Tests** [`tests/adoption/library_adoption_test.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/tests/adoption/library_adoption_test.go),
  `tests/contract/foundation_test.go`

### W1D · T1 · logging and telemetry parity

- **After** W1C
- **Parity** Protect credential and identity values at their source. Keep safe business fields, including token counts. Preserve correlation without sampling, isolated providers, bounded attributes and independent exporter shutdown.
- **Verify** Capture real logs and spans, including formatted and nested data. Exclude secrets, raw paths and exporter errors. Check outage, recovery, deadlines and one decision per command.
- **Go** [`service/log.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/service/log.go),
  `telemetry/correlation/log.go`, `telemetry/runtime.go`, `telemetry/otelmetric/instruments.go`,
  `telemetry/oteltrace/config.go`, `telemetry/oteltest/oteltest.go`, `service/metrics.go`,
  `telemetry/correlation/correlation.go`, `telemetry/otelviews/views.go`,
  `telemetry/oteltest/log.go`
- **Tests** [`service/log_test.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/service/log_test.go),
  `telemetry/runtime_test.go`, `telemetry/otelviews/views_test.go`,
  `telemetry/telemetry_test.go`, `telemetry/correlation/benchmark_test.go`,
  `telemetry/otelmetric/instruments_test.go`, `telemetry/oteltrace/config_test.go`,
  `telemetry/runtime_internal_test.go`, `telemetry/shutdown_test.go`,
  `telemetry/oteltest/log_test.go`, `tests/contract/logging_test.go`

### W1E · T1 · HTTP parity

- **After** W1C
- **Parity** Preserve custom responses and method headers, no-store on final API and probe responses, bounded binary and bodyless input, and one final status after hints. Cap protected input before decoding.
- **Verify** Compare HTTP 408 request_timeout and 413 too_large. Test malformed query, limits overriding route defaults, custom 404 and 405, missing challenge and a panic after commitment.
- **Go** [`web/body.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/web/body.go),
  `web/problem.go`, `web/request.go`, `web/response.go`
- **Tests** [`web/body_test.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/web/body_test.go),
  `web/routes_test.go`, `web/server_test.go`, `tests/contract/tls_usage_test.go`,
  `web/export_test.go`, `web/hotpath_test.go`

### W1F · Integration · portable checks and signals

- **After** W1D, W1E
- **Parity** Carry over import and artifact isolation, executed-test checks and portable monitoring. Extend existing checks per profile as capabilities land. Keep opt-in suites separate.
- **Verify** Catch a transitive forbidden dependency, an empty required suite and a signal whose labels no longer match its alert. Run the independent-copy checks without a Go checkout.
- **Go** [`dev/checkboundaries/main.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/dev/checkboundaries/main.go),
  `dev/checknoskip/main.go`, `deploy/observability/prometheus-rules.yaml`,
  `deploy/observability/grafana-application-diagnostics.json`
- **Tests** [`dev/checkboundaries/main_test.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/dev/checkboundaries/main_test.go),
  `dev/checknoskip/main_test.go`, `tests/contract/operations_signals_test.go`

### W1G · T2 · managed HTTP

- **After** W1C, W2A, W2B
- **Parity** Keep a simple router entry point. Add managed settings, early client attachment, optional export and reverse cleanup only for processes using them.
- **Verify** Fail after attachment and before bind. Preserve the startup cause, drain on cancellation and show the minimal binary omits export and database clients.
- **Go** [`managedhttp/run.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/managedhttp/run.go),
  `internal/httpassembly/main.go`, `internal/httpassembly/serve.go`, `service/command.go`,
  `service/listener.go`
- **Tests** [`managedhttp/run_test.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/managedhttp/run_test.go),
  `internal/httpassembly/failure_test.go`

## Foundation comparison

Source inspection at [Rust 2f60f28](https://github.com/Dankosik/nilshift-rs/tree/2f60f282d76ff90dce384656ff479375d619d83e/platform)
includes PRs #1 through #8. W1A–C describe the merged foundation.
Recheck changed behavior at the owning boundary before declaring parity.

| Surface | Evidence and remaining work |
| --- | --- |
| Problems | Go and Rust now agree on 408 `request_timeout` and 413 `too_large`. W1E still checks custom responses, protected limits and cache headers |
| Logging | Go protects sensitive values at source and preserves unrelated fields. W1D tests actual emitted records. Avoid a field-name masking dictionary |
| Readiness | [Go request admission](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/web/request.go) uses a request slot for readiness. [Rust ADR 007](decisions/007-operations.md) explicitly keeps a saturated instance in rotation. Keep the Rust policy visible as a parity difference in W2F. Resolve the trade-off before claiming identical behavior |
| Libraries | Use documented library behavior unless a caller, an external obligation or a concrete failure justifies extra machinery. Translate guarantees into Rust tests and keep implementation-specific choices local |

## What closes a wave

- Exercise each public operation and its recovery path through the smallest
  real boundary. Keep counts and named failures. For durable work use real
  PostgreSQL roles, independent observers and process termination. A mock
  response cannot establish a commit.
- Run the repository checks for touched surfaces. Foundation supplies
  `just check`, `just test-process`, `just test-otlp`, `just test-integration`,
  `just artifacts`, `just test-image` and `just test-adoption`. Extend the
  relevant checks for new profiles. Preserve the PR workflow's `just verify`.
- For each shipping process, build it separately, inspect its dependency
  graph and retained code, then start with only its own settings and grants.
  Recheck the minimal HTTP profile. Verify an independent product workspace
  can build the selected platform without upstream fixtures.
- Document startup, operating limits, bounded diagnostics, failure signals,
  recovery steps and rollback constraints beside the owner. For persisted
  formats, expand first, deploy compatible readers before writers and
  preserve pending work. Identify when rollback requires forward repair.
- State what the next service reuses, what it must decide and which claims
  remain unverified. A passing fixture establishes a platform contract.
  The [overnight test](vision.md#the-overnight-test) and real product adoption
  remain separate release evidence after examples resume.

## Coverage boundary

The task references cover the tracked files under Go `internal/platform/`
at the pinned revision, including nested packages, embedded SQL and test
helpers. This is a source inventory. The tests in the cards are starting
points for proving behavior. Check adjacent callers and operator paths
before reporting parity.

[Go pattern studies](https://github.com/Dankosik/nilshift/tree/66c70edb07c8420c98d508d651708c6d6256e720/docs/patterns) inform the failure cases.
Services still decide when to charge, compensate, publish or retain a
report. The platform supplies reusable payment execution, export jobs and
provider-specific evidence handling. Keep example business models outside
the platform. Reference coverage alone cannot establish runtime parity.
