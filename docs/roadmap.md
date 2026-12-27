# Tier 1 and Tier 2 platform roadmap

[ADR 008](decisions/008-go-parity.md) makes Go nilshift the canonical
platform reference. The 63 tasks below describe the target. They do
not certify a working port. The [Phase 0 evidence](../probes/README.md)
covers isolated experiments.

**Start here.** At Rust main `d359f89`, [Foundation PR #1](https://github.com/Dankosik/nilshift-rs/pull/1)
proposed W1A–C at `dbb4c9d`. Recheck the merged revision. After W1C,
close the [Foundation gaps](#foundation-comparison) alongside the
[first storage assignments](roadmap/core.md#first-parallel-assignments).
Examples in Go supply evidence. Building Rust product examples stays deferred.

## Go reference

[Go platform](https://github.com/Dankosik/nilshift/tree/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/internal/platform) · [Assembly guide](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/docs/building-a-service.md) · [Release](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/docs/operations/release.md) · [Restore](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/docs/operations/restore.md)

Use commit `ee1a5a1d61b76964de4fe7dc9333278fedc84f7d`. Each task links its starting
source and test at this revision. Short paths start at `internal/platform/`.
Paths under `tests/`, `dev/`, `build/`, `deploy/`, `docs/` and `examples/`
start at the Go repository root. Read the applicable decisions below,
then follow the named files to a real caller and its failure cases.
Use the pinned links or `git show <revision>:<path>` in a Go checkout.
Check the relevant changes since that revision before implementing.

| Go ADR | Decision to preserve | Rust tasks |
| --- | --- | --- |
| [001](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/docs/decisions/001-stdlib-foundation.md) | Layer direction and standard application boundaries | All waves |
| [003](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/docs/decisions/003-distribution.md) | Source ownership, independent copies and dependency selection | W1C, W1F, W2I, W4H |
| [004](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/docs/decisions/004-contracts.md) | Contract generation, authorization, delegation and recovery | W3, W6, W7A, W7D–E |
| [005](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/docs/decisions/005-delivery-profile.md) | Local jobs, publication, consumption, retention and repair | W4, W5, W6G–N |
| [006](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/docs/decisions/006-observability.md) | Diagnostics, correlation, runtime signals and export | W1D, W1F and each operating profile |
| [007](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/docs/decisions/007-release.md) | Backend handoff, compatible rollout and restore | W2J, W3H, W4H, W5F, W6N |
| [008](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/docs/decisions/008-cache.md) | Optional, non-authoritative cache | W7B |
| [009](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/docs/decisions/009-repository.md) | Import isolation, test integrity and generation checks | W1F, W3I |
| [010](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/docs/decisions/010-build.md) | Parameterized non-root build and externalized inputs | W1C and each new executable |
| [011](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/docs/decisions/011-postgres.md) | Roles, migrations and transactions | W2, W3C, W4D, W5J |
| [012](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/docs/decisions/012-runtime.md) | Lifecycle, transport, budgets and outbound HTTP | W1, W2, W3A, W5G, W6A–B |

The baseline includes the shared outbound client from Go PR #340 and
the migration lock defaults from #352. W3A and W5G have different trust
and retry requirements. A provider client cannot silently substitute for
issuer discovery or telemetry export.

### Go callers to trace

| Tasks | Start at the consumer and follow the selected profile |
| --- | --- |
| W1 | [Standalone process](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/examples/standalone/cmd/standalone/main.go) |
| W2 | [Ordinary database API](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/examples/payments/internal/app/server.go) and [one-shot migrator](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/examples/invitations/cmd/migrate/main.go) |
| W3 | [Protected mount](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/examples/invitations/internal/app/server.go), [winning write](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/examples/invitations/internal/svc/create.go) and [replay](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/examples/invitations/internal/svc/replay.go) |
| W4–W5 | [Enqueue](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/examples/invitations/jobs/producer/enqueue.go), [worker](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/examples/invitations/jobs/cmd/worker/main.go) and [mail migrations](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/examples/invitations/jobs/cmd/migrate/main.go) |
| W6A–F | [Delegating caller](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/examples/invitations/rpc/portal.go) and [RPC owner](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/examples/invitations/rpc/server.go) |
| W6G–N | [Publication](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/examples/invitations/events/producer/writer.go), [relay](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/examples/invitations/events/worker/relay.go) and [subscriber](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/examples/invitations/events/mail/subscriber/subscriber.go) |
| W7 | [Browser](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/examples/booking/site/server.go), [display](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/examples/notes/internal/display/display.go), [attachments](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/examples/attachments/internal/app/server.go), [pages](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/examples/booking/internal/pages/reservations.go) and [edits](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/examples/notes/internal/notes/rename.go) |

## Choose a wave

| Wave | Tier 1 · independent capabilities | Tier 2 · what a caller can reuse | Completion evidence |
| --- | --- | --- | --- |
| [W1 · Foundation](#w1-foundation) | Configuration, HTTP, server TLS, telemetry | Stateless HTTP runner | Independent build, request and shutdown |
| [W2 · Runtime and storage](roadmap/core.md#w2-runtime-and-storage) | Resource lifetime, deadlines, PostgreSQL, migrations | Database API and one-shot migrator | Lost commit reply and session loss under real roles |
| [W3 · Protected commands](roadmap/core.md#w3-protected-commands) | Issuer trust, access tokens, receipts | Protected routes, API and command execution | One decision under contention, revoked access hides replay |
| [W4 · Local jobs](roadmap/delivery.md#w4-local-jobs) | Enqueue, execution, maintenance | Transactional handoff and worker runner | Kill a worker and recover the same obligation |
| [W5 · External effects](roadmap/delivery.md#w5-external-effects) | HTTPS client, Resend, SMTP, templates, evidence | Delivery and reconciliation | Distinguish lost acceptance, authorized retry and new work |
| [W6 · Independent services](roadmap/independent.md#w6-independent-services) | Peer trust, RPC, events, broker, durable records | Delegation, relay, subscriber, repair | Recover after lost acknowledgement and independent restore |
| [W7 · Optional capabilities](roadmap/independent.md#w7-optional-capabilities) | Browser identity, caching, storage, resource protocols | Only workflows justified by a caller | Prove each selected guarantee and absence from other binaries |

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
| W1C accepted | W1D telemetry, W1E HTTP, W2A lifetime, W2B settings, W2C pool and W2D migrations. W3B can design bindings separately from HTTP body handling |
| W2A available | W2E needs W2C, W2F needs W1E and W2G needs W2B plus W2D. W1F can close portability checks while these converge |
| W2B available | W3A issuer transport, W5G provider transport and W5H messages can start separately. W7C can qualify storage independently |
| W2G available | W3C receipt storage and W4A queue qualification can use separate databases. W5B also needs W2E |
| W4A accepted | W4B enqueue with W2E, W4C execution and W4D queue migration. W4G and W4I follow W4C |
| W5H available | W5I SMTP can proceed while W5A integrates W5G. W5J needs only queue migration and delivery storage |
| W6 and W7 | Follow the separate RPC, event and optional profiles. W6G and W7D can start as early as W1C |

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
- **Parity** Match strict startup, loopback isolation, TLS identity checks, connection and request limits, health probes and optional telemetry. Keep Rust TOML and native handlers.
- **Verify** Reject duplicate settings and malformed identity before bind. Test saturation, unread bodies, cancellation, strict JSON and collector loss.
- **Go** [`service/config.go`](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/internal/platform/service/config.go),
  `service/tlskeypair/load.go`, `web/server.go`, `telemetry/telemetry.go`, `web/json.go`
- **Tests** [`service/config_test.go`](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/internal/platform/service/config_test.go),
  `web/json_test.go`, `web/server_test.go`, `telemetry/telemetry_test.go`,
  `service/server_test.go`, `service/tlskeypair/load_test.go`

### W1B · T2 · `http-api`

- **After** W1A
- **Parity** Mount only after validation. Preserve one response owner, panic handling, readiness withdrawal and bounded signal-driven shutdown.
- **Verify** Exercise a real process. Refuse new work while draining admitted callers. Observe redacted startup failures and nonzero exit on drain expiry.
- **Go** [`httpapi/main.go`](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/internal/platform/httpapi/main.go),
  `web/serve.go`
- **Tests** [`httpapi/main_test.go`](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/internal/platform/httpapi/main_test.go),
  `httpapi/failure_test.go`, `web/serve_test.go`, `tests/contract/standalone_test.go`

### W1C · Integration · PR #1

- **After** W1B
- **Parity** Confirm the actual PR revision and adopt the merged Foundation baseline. Keep standalone transport, TLS and OTLP independently selectable.
- **Verify** Build offline after fetch, use one parameterized non-root image build with external settings and secrets and run a renamed copy without upstream fixtures, SQL, broker or external collector. Reuse verified PR evidence.
- **Go** [`build/Dockerfile`](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/build/Dockerfile),
  `dev/smoke_image.sh`
- **Tests** [`tests/adoption/library_adoption_test.go`](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/tests/adoption/library_adoption_test.go),
  `tests/contract/foundation_test.go`

### W1D · T1 · logging and telemetry parity

- **After** W1C
- **Parity** Match source-side redaction, safe business fields, correlation without sampling, instance identity, provider isolation, runtime health, bounded dimensions and exporter shutdown. Use meaningful Rust runtime observations.
- **Verify** Capture nested fields, operation references and spans under collector failure. Check redaction and distinct instances. Reject raw identifiers in labels. Document runtime-specific substitutions. Check export timeouts, redirects, header and body limits, and collector restart.
- **Go** [`service/log.go`](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/internal/platform/service/log.go),
  `telemetry/correlation/log.go`, `telemetry/runtime.go`, `telemetry/otelmetric/instruments.go`,
  `telemetry/oteltrace/config.go`, `telemetry/oteltest/oteltest.go`, `service/metrics.go`,
  `telemetry/correlation/correlation.go`, `telemetry/otelviews/views.go`
- **Tests** [`service/log_test.go`](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/internal/platform/service/log_test.go),
  `telemetry/runtime_test.go`, `telemetry/otelviews/views_test.go`,
  `telemetry/telemetry_test.go`, `telemetry/correlation/benchmark_test.go`,
  `telemetry/otelmetric/instruments_test.go`, `telemetry/oteltrace/config_test.go`,
  `telemetry/runtime_internal_test.go`, `telemetry/shutdown_test.go`

### W1E · T1 · HTTP parity

- **After** W1C
- **Parity** Close HTTP parity gaps including bodyless requests, bounded binary reads, strict object input, public problem codes, no-store, challenge and method headers and committed-response ownership.
- **Verify** Compare exact wire output on body overflow, malformed input, early refusal, timeout and panic after response commitment. Check a valid binary upload and connection reuse.
- **Go** [`web/body.go`](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/internal/platform/web/body.go),
  `web/problem.go`
- **Tests** [`web/body_test.go`](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/internal/platform/web/body_test.go),
  `web/routes_test.go`, `web/server_test.go`, `tests/contract/tls_usage_test.go`,
  `web/export_test.go`, `web/hotpath_test.go`, `web/server_unix_test.go`

### W1F · Integration · portable checks and signals

- **After** W1D, W1E
- **Parity** Carry over import and artifact isolation, executed-test checks and portable monitoring. Extend existing checks per profile as capabilities land. Keep opt-in suites separate.
- **Verify** Catch a transitive forbidden dependency, an empty required suite and a signal whose labels no longer match its alert. Run the independent-copy checks without a Go checkout.
- **Go** [`dev/checkboundaries/main.go`](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/dev/checkboundaries/main.go),
  `dev/checknoskip/main.go`, `deploy/observability/prometheus-rules.yaml`,
  `deploy/observability/grafana-application-diagnostics.json`
- **Tests** [`dev/checkboundaries/main_test.go`](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/dev/checkboundaries/main_test.go),
  `dev/checknoskip/main_test.go`, `tests/fixtures/adoptiontest/copy_test.go`,
  `tests/contract/operations_signals_test.go`

## Foundation comparison

Source inspection of Rust `dbb4c9d` against the pinned Go revision found
open differences. Keep the existing W1 checks and test these separately.

| Surface | Observed in the PR | Follow-up |
| --- | --- | --- |
| HTTP | [Problem mapping](https://github.com/Dankosik/nilshift-rs/blob/dbb4c9d39dc5ddf43011f1311b401d15353ccc1d/platform/bricks/web/src/lib.rs) uses `too_large` and `request_timeout`. Go uses `payload_too_large` and `timeout` | W1E compares wire output, including bodyless and binary requests. Protect released clients when reconciling differences |
| Logs | The [telemetry guide](https://github.com/Dankosik/nilshift-rs/blob/dbb4c9d39dc5ddf43011f1311b401d15353ccc1d/platform/bricks/telemetry/README.md) assigns field safety to the caller. Go also redacts at the logging boundary | W1D exercises nested sensitive fields, safe product fields and runtime signals |
| Lifecycle | [Readiness](https://github.com/Dankosik/nilshift-rs/blob/dbb4c9d39dc5ddf43011f1311b401d15353ccc1d/platform/bricks/web/src/admission.rs) checks admission. The router factory is synchronous | W2A, W2F and W2H introduce required dependency checks and resource lifetime for stateful processes |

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

[Go pattern studies](https://github.com/Dankosik/nilshift/tree/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/docs/patterns) inform the failure cases.
Product-owned sagas, settlement, exports and reservation rules remain
with their owners. Use the existing Go examples as reference callers.
Do not invent a generic saga engine or a shared business model to mirror
an example. Retain the platform mechanisms those callers depend on.
