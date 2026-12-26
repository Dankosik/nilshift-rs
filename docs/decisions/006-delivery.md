# ADR 006 · Local jobs and independent delivery

**Accepted semantics. River is a conditional implementation choice.**

Use a transactional job in the service database for mandatory local follow-up. Persist the business decision and the obligation together. A local worker can have a separate release and role while sharing the same business owner. A broker is unnecessary for that topology.

## Conditions for a queue

- Accept a native SQLx transaction. An enqueue failure must undo the business write. A replay must leave the existing obligation alone.
- Keep producer insertion, worker execution and schema upgrades separate. Verify actual grants, executable content and session continuity.
- Every eligible leader understands retained kinds and keeps unresolved cancelled and exhausted work. A worker with a partial registry stays out of elections. Keep at least one eligible leader. Disable privileged maintenance on runtime roles.
- Establish that the delivery contract and third-party distribution terms fit the adopter. The [phase-zero record](../../probes/README.md) documents the remaining scope of queue permissions and licensing.

If any mandatory condition fails, evaluate a maintained alternative against the same tests before storing real work. Do not ship parallel implementations or build a scheduler to avoid this decision.

## Crossing owners

When independent consumers need the same fact, persist an immutable outbox job. Preserve the event ID, original bytes and destination through retries. A relay verifies acknowledgement from JetStream. Each logical subscriber commits its own inbox receipt, effect and required follow-up before acknowledging. Quarantine conflicting content durably. Replay evidence must cover retained messages, repairs and restores.

A database job cannot prove an external effect happened once. Store a stable provider reference before starting the call. Reconcile lost replies under that identity. Intentional resends are new product decisions. Irreversible effects without safe repetition or confirmation require an explicit operator path.

[Decision register](README.md)
