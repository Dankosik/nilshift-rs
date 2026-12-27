# Durable local work and external effects

[Roadmap and assignment rules](../roadmap.md) · [Core tasks](core.md) ·
[Independent services](independent.md)

## W4 Local jobs

**Promise.** One local commit records both the decision and the work owed.
A new worker can recover interrupted attempts. A producer needs neither
worker privileges nor a broker. Job completion alone proves no remote effect.

### Choose the queue before depending on it

| ID | Owner | After | Deliverable | Prove it |
| --- | --- | --- | --- | --- |
| W4A | T1 · queue qualification | W2G | Select a queue for the intended authority and distribution model or record the blocking condition | Run the checks below against the selected version and actual roles |

Start with River, the conditional
candidate in [ADR 006](../decisions/006-delivery.md). Re-run the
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

| ID | Owner | After | Deliverable | Prove it |
| --- | --- | --- | --- | --- |
| W4B | T1 · producer | W4A, W2E | Insert typed, versioned work on a borrowed transaction. Keep queue identity distinct from attempt and business identity | Deny enqueue under a real role. Neither the change nor the job survives. With valid grants both share one transaction |
| W4C | T1 · execution | W4A | Bound claims and attempts, register retained kinds, limit leadership eligibility and expose pending, exhausted and interrupted work | Kill an active worker and observe successor recovery. A partial registry cannot lead. Loss of every eligible leader is visible |
| W4D | T2 · queue migration | W4A | Extend the migrator with the dependency's own ledger and service grants under one session lock. Keep the plain database profile unchanged | Interrupt between queue and service upgrades. A successor resumes under a new lock. Repeat with revoked privileges and on an unchanged schema |
| W4E | T2 · worker runner | W4C, W4D | Compose role checks, pool, claim limits, leadership, signals, bounded drain, telemetry and cleanup. Keep execution usable without an HTTP listener | Stop during a claim. Stop taking new work, observe the old attempt or its recovery and refuse a clean exit on drain expiry |
| W4F | T2 · transactional handoff | W3F, W4B, W4D | Attach enqueue to the winning command and preserve direct transaction use. Never enqueue on replay. Keep provider clients outside the producer | Race identical commands, lose a reply and replay. Count exactly one change, one receipt and one original job. A failed enqueue rolls all three back |
| W4G | T1 · retention and repair | W4C | Bound preview and cleanup by approved kind, state, cutoff and batch. Preserve unresolved obligations and versions needed during rollback | Run cleanup with mixed kinds and concurrent recovery. Show unapproved rows survive. An old binary missing a retained decoder cannot take leadership |
| W4H | Integration · recovery and packaging | W2I, W4E, W4F, W4G | Run producer, worker and migrator independently. Publish operating steps for missing leadership, failed attempts, inspection and repair in the repository | Exercise process death and restart with the selected queue. Inspect artifacts and grants. A local deployment has no broker or external provider requirement |

W4B, W4C and W4D can proceed independently once qualified and their
prerequisites hold. W4G owns maintenance policy mechanics. W4C owns claims
and leadership. Keep SQL migration changes with W4D.

**Handoff.** Services choose payload meaning, job kinds, deadlines, retry
eligibility, retention and manual repair authority. The platform handles
atomic insertion, worker lifetime, observable attempts and safe cleanup.

**Go references.** `jobs/enqueue`, `jobs/migrate`, `jobs/registry.go`,
`jobs/prune.go` and `worker`.

## W5 External effects

**Promise.** Persist one obligation before contacting a provider. If the
reply disappears, the operator can tell what is known, what remains owed
and which action is safe. Begin with one mail provider. Defer additional
protocols until an adopter needs their distinct delivery guarantees.

| ID | Owner | After | Deliverable | Prove it |
| --- | --- | --- | --- | --- |
| W5A | T1 · provider adapter | W3A | Select one real provider API. Document identity, deduplication window, inquiry support, timeouts, rate limits and definitive versus ambiguous outcomes | Use a controlled endpoint to accept a request and drop its reply. Preserve uncertainty. Record provider sandbox evidence separately when authorized |
| W5B | T1 · delivery evidence | W2G, W2E | Persist delivery reference, provider key, deadline, attempt state and reconciliation evidence. Keep sensitive content out of diagnostics | Compete for one delivery. Reject stale completion. Restart after recording dispatch intent. A pending or uncertain record stays visible |
| W5C | T2 · producer workflow | W4F, W5B | Commit the delivery record and linked job with the winning mutation. Separate recovery of the original request from an explicitly authorized new send | Replay creates no delivery. A new approved intent gets a distinct identity. Failed enqueue leaves no delivery. Provider outage does not block local replay |
| W5D | T2 · delivery worker | W4E, W5A, W5B | Recheck eligibility and deadline, release SQL resources, call the provider, then persist evidence under a reserved budget. Schedule quota holds without spending send attempts | Block the remote call and observe no open transaction. Kill after remote acceptance. Respect quota and expiry across restart without blind resend |
| W5E | T2 · reconciliation | W5D | Recover under the original reference. Query when supported. Permit repetition only under documented guarantees. Surface unresolved cases to an authorized operator | Lose the local confirmation after acceptance. An inquiry cannot initiate a send. Outside the safe window, automatic repetition stops and the obligation remains inspectable |
| W5F | Integration · operating contract | W3H, W4H, W5C, W5E | Check independent producer and worker credentials, backlog age, attempt outcomes and recovery notes. Separate controlled tests from verified provider behavior | Replay during provider failure. Confirm only the worker needs provider access. Demonstrate rollback with pending deliveries and identify any live acceptance still unverified |

**Handoff.** The product owns recipient, template, quota, cancellation,
eligibility and whether a second send is permitted. The platform owns
transport, stable references, persistence and recovery mechanics. A
provider accepting a message cannot establish recipient delivery.

**Go references.** `mail/enqueue`, `mailjob`, `mail/resend`,
`mail/worker/quota.go`, `mail/resendworker` and `mail/smtp`. Compare
their failure semantics before promising automatic recovery.
