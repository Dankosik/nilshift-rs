# Tier 1 and Tier 2 platform roadmap

**Start here.** Once Foundation lands, start W2A, W2B, W2C and W2D
together. The first useful checkpoint is a PostgreSQL-backed process that
can lose a commit reply, drain safely and report what it actually knows.
The next checkpoint lets an authorized caller recover the saved result.

This is a work plan. The [decisions](decisions/README.md) govern behavior.
[Phase 0](../probes/README.md) demonstrated isolated paths. At the planning
baseline, Rust main was `d359f89` and [Foundation PR #1](https://github.com/Dankosik/nilshift-rs/pull/1)
was open at `dbb4c9d`. W1 describes that proposal. W2–W7 are planned.
Check the merged revision before assigning work.

## Choose a wave

| Wave | Tier 1 · independent capabilities | Tier 2 · what a caller can reuse | Completion evidence |
| --- | --- | --- | --- |
| [W1 · Foundation](#w1-foundation) | Configuration, HTTP, server TLS, telemetry | Stateless HTTP runner | Independent build, request and shutdown |
| [W2 · Runtime and storage](roadmap/core.md#w2-runtime-and-storage) | Resource lifetime, deadlines, PostgreSQL, migrations | Database API and one-shot migrator | Lost commit reply and session loss under real roles |
| [W3 · Protected commands](roadmap/core.md#w3-protected-commands) | Issuer trust, access tokens, receipts | Protected routes, API and command execution | One decision under contention, revoked access hides replay |
| [W4 · Local jobs](roadmap/delivery.md#w4-local-jobs) | Enqueue, execution, maintenance | Transactional handoff and worker runner | Kill a worker and recover the same obligation |
| [W5 · External effects](roadmap/delivery.md#w5-external-effects) | Outbound transport, provider adapter, evidence | Delivery and reconciliation | Distinguish lost acceptance, authorized retry and new work |
| [W6 · Independent services](roadmap/independent.md#w6-independent-services) | Peer trust, RPC, events, broker, durable records | Delegation, relay, subscriber, repair | Recover after lost acknowledgement and independent restore |
| [W7 · Optional capabilities](roadmap/independent.md#w7-optional-capabilities) | Browser identity, caching, storage, resource protocols | Only workflows justified by a caller | Prove each selected guarantee and absence from other binaries |

Use W2–W5 for one owner with local work. Stop at W3 for a protected API
without jobs. W6 has independent RPC and messaging tracks. W7 is a menu.
A team can pull a task forward when its prerequisites and trigger hold.
No product examples, business schemas or application workflows are scheduled.

## How to schedule work

Each task ID gives one assignable outcome. **After** lists delivery
prerequisites. A task may start when those results are available together.
For instance, W3C needs W2G to test its SQL under real roles. Its Tier 1
code never imports the Tier 2 migrator.
Wave numbers express priority. Rows with independent inputs can overlap
across waves. Keep a single writer per shared file and use separate
worktrees for concurrent changes.

| When | Work that can proceed together |
| --- | --- |
| W1C accepted | W2A process lifetime, W2B settings and trust, W2C SQLx pool, W2D migration plan |
| W2A available | W2F HTTP readiness can start immediately. Add W2E supervised writes once W2C lands and W2G migrator once W2B and W2D land |
| W2B available | W3A outbound transport for discovery. W3B can proceed from W1C alone |
| W2G available | W3C receipt storage and W4A queue qualification can use separate databases |
| W3F, W4B and W4D available | W4F proves atomic command plus job. W5A can qualify the provider as early as W3A |
| Independent ownership confirmed | Start RPC and event work separately. The relay can wait for workers without blocking peer calls |

**Integration ownership.** The wave integrator owns common workspace
versions, lockfile resolution, shared verification scripts, CI and guide
navigation. Each task owns its module, public contract tests, relevant
SQL and operating notes. Submit necessary manifest changes with the task.
Resolve shared edits once against the integrated tree. Split a row if its
parts have separate owners. Combine rows when the only useful change is a
single small diff. Choose PR boundaries around independently reviewable
changes.

**Design from the caller.** Before implementing a brick, name its first
assembly or direct caller and sketch the success, refusal and recovery
paths using ordinary Rust types. Build the Tier 1 behavior first. Use it
in Tier 2 as soon as its inputs exist. A test target can exercise a runner
or a borrowed transaction. Keep test identities, failure injection and
process drivers outside the platform. Defer speculative public APIs until
a caller can justify them. Promote evidence from probes without importing
probe code. Leave domain-specific choices to the adopting service.

## W1 Foundation

| ID | Owner | After | Acceptance |
| --- | --- | --- | --- |
| W1A | T1 · `config`, `web`, `tls`, `telemetry` | Phase 0 | Check strict startup, HTTP limits, TLS failure, local diagnostics and optional export |
| W1B | T2 · `http-api` | W1A | Run an ordinary Axum router. Prove saturation, withdrawal, drain and bounded cleanup with real signals |
| W1C | Integration · PR #1 | W1B | Confirm checks on the revision to adopt, merge through normal review, verify the isolated copy and keep the minimal profile free of database and queue dependencies |

Reuse the existing W1 checks. Close verified gaps only. In the reviewed
revision, `/readyz` tests admission capacity, the router factory is
synchronous and the HTTP deadline ends the wait for the handler. W2 adds
dependency checks, resource acquisition and ownership of ongoing writes
where those become necessary.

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

## Reference policy

Use the [Go platform at b105bd9c](https://github.com/Dankosik/nilshift/tree/b105bd9c0859399d4fbaead2fd29c0d55e05dcb5/internal/platform)
and its [assembly guide](https://github.com/Dankosik/nilshift/blob/b105bd9c0859399d4fbaead2fd29c0d55e05dcb5/docs/building-a-service.md)
for observable behavior and failure cases. Task pages name paths relative
to that snapshot. Rust owns package boundaries, public APIs and dependency
choices. Prefer existing modules and native Axum, Tower, SQLx and Tokio
interfaces. Split packages when dependencies, privileges or release
ownership differ. Keep Tier 1 usable directly and free of Tier 2 imports.
