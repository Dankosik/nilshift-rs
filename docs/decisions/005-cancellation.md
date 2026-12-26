# ADR 005 · Cancellation and uncertain writes

**Accepted.** A caller can stop waiting before a write finishes. The process owns the admitted work, the caller owns its original request identity and the database owns the committed facts.

## Outcomes

| Evidence | What the caller can do |
| --- | --- |
| Confirmed commit | Use the saved result and follow its resource reference |
| Confirmed rollback | Retry only if the operation is eligible and time remains |
| Lost response, interrupted commit or ambiguous driver result | Reconcile with the original identity. Do not generate a replacement key |
| Expired or missing proof beyond the recovery window | Stop automatic retries and reconcile with the owner |

A dropped future cannot prove what a remote system did. Check cancellation while abandoning a write is still safe. Keep a bounded, supervised task in charge of the commit once it starts. Discard a connection whose state cannot be established. Surface an unresolved outcome to supervision even if the response channel disappeared. Never turn a network deadline into an automatic write retry.

## Process lifetime

Close admission and withdraw readiness before draining. Retain capacity for the lifetime of the work. Join tasks before closing dependencies. After the drain deadline, fail the process and let recovery use persistent evidence. Treat logs and traces as diagnostics.

## Consequences

There is a cost for supervision and for retaining recovery evidence. Keep it on operations that need it. A disposable read has simpler cancellation semantics. Retest cancellation at real database boundaries when the driver changes.

[Decision register](README.md)
