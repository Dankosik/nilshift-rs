# Independent services and optional capabilities

[Roadmap and assignment rules](../roadmap.md) · [Core tasks](core.md) ·
[Local delivery](delivery.md)

## W6 Independent services

Open a track when ownership actually separates. For a required immediate
answer, use the RPC track. For an independent reaction to a committed fact,
use the event track. Each track can ship independently. Neither depends on
mail. Keep provider credentials and business policy with the responsible
owner.

### RPC and delegated identity

| ID | Owner | After | Deliverable | Prove it |
| --- | --- | --- | --- | --- |
| W6A | T1 · peer transport | W2A, W2B | Establish mTLS workload identity, unary server and client limits, method policy, health and bounded drain. Generate ordinary wire types from Protobuf | Wrong peer or method is refused before application work. Stop admission and drain a real connection. A client-only process starts without server keys |
| W6B | T1 · peer outcomes | W6A | Carry deadline reserves and differentiate read failures, pre-dispatch refusal and unconfirmed writes. Keep retries explicit | Cut the response after dispatch. A caller cannot infer rollback from timeout or retry an uncertain write under a new identity |
| W6C | T1 · delegation | W3D | Exchange explicitly for a target audience and operation scopes. Separate workload credentials from delegated user identity | Refuse wrong audience, expired credentials and scope drift. Observe that inbound authorization metadata is never forwarded wholesale |
| W6D | T2 · RPC runner | W6B | Compose server lifetime, typed method binding, peer checks, telemetry and readiness. Support service-only calls without a user exchange | Execute a generated client against a separate process. Check health, shutdown and failure mapping without an identity provider for service-only traffic |
| W6E | T2 · delegated call | W6C, W6D | Coordinate exchange, remaining budget, isolated metadata and one logical call. Preserve the original operation identity where recovery requires it | A peer alone cannot perform a delegated operation. Refuse insufficient scopes before exchange. A later token expiry cannot rewrite the recorded outcome |
| W6F | Integration · independent recovery | W6E, W3H | Verify the write owner can reauthorize and recover after its caller loses the response. Exercise independent rollout and rollback | Disconnect after owner commit. Recover the same result with fresh authority. Revoke access and withhold both response and conflict. Show no peer call holds a local transaction |

**Handoff.** The product owns method contracts, permitted peers, user
authority, consequences of partial reads and recovery scope. The platform
supplies transport, deadlines, identity handling and outcome classification.

**Go references.** `peer/rpctls`, `peer/rpcclient`, `peer/outcome.go`,
`delegation` and `delegation/unary`.

### Durable events and repair

| ID | Owner | After | Deliverable | Prove it |
| --- | --- | --- | --- | --- |
| W6G | T1 · event contract | W1C | Bind a stable event identity, contract version, immutable bytes, destination and bounded metadata. Keep trace data separate from identity | Verify old and new readers against retained wire fixtures. Re-encoding must never silently change a stored publication |
| W6H | T1 · broker | W2A, W2B | Connect to JetStream with scoped credentials, bounded publish and pull limits, explicit acknowledgements and recovery signals | With a real broker, withhold acknowledgement and restart a consumer. Verify redelivery, bounded admission and separation of publish and consume privileges |
| W6I | T1 · outbox recording | W6G, W4B | Persist publication as an immutable transactional job. Preserve event ID, original bytes and destination across attempts | Roll back the local change and observe no publication. Commit with the broker down. Verify the writer has no broker credentials or client dependency |
| W6J | T1 · inbox storage | W6G, W2E, W2G | Bind logical consumer and event identity to immutable content. Provide transaction-local duplicate detection, conflict quarantine and evidence retention | Race deliveries. Exact duplicates apply once. Conflicting bytes survive inspection. A rolled-back attempt stays eligible for delivery |
| W6K | T2 · relay | W6H, W6I, W4E | Publish outside SQL, require broker acknowledgement before completion, preserve the original publication on retry and expose exhausted work | Lose the acknowledgement after acceptance. Republish under the same identity and inspect bytes and destination. A broker outage leaves the writer available |
| W6L | T2 · subscriber | W6H, W6J | Commit receipt, local effect and required follow-up before acknowledgement. Bound in-flight work. Allow a subscriber without a local queue | Kill after commit before acknowledgement. Redelivery has no second effect. A failed commit leaves no success acknowledgement. Durable quarantine precedes disposition |
| W6M | T2 · authorized repair | W6L | Reapply a quarantined delivery and record resolution atomically. Separate inspection from repair. Preserve original evidence on failure | Race two repair attempts. Observe one decision and no lost evidence. Simulate an interrupted repair and verify the next safe action |
| W6N | Integration · restore and release | W6K, W6M, W4H | Restore producer, broker and consumer independently. Define retained evidence, pause points and operator steps for each gap | Exercise duplicate publication, broker generation change and a consumer restored behind acknowledged progress. Identify missing history and stop automatic repair when evidence is insufficient |

W6G and W6H can start together. W6I and W6J own separate stores. W6K
and W6L can proceed in parallel. W6N joins relay and subscriber for an
end-to-end recovery claim. Include W4B and W4D when a subscriber owes a
local job. An ordinary subscriber needs neither producer nor relay access.

**Handoff.** Products own fact meaning, destination, logical subscriber
identity, ordering, gap policy, compensation and approval to repair. There
is no cross-store atomic commit. Retention covers replay, repair and
restore windows chosen by the owners.

**Go references.** `event`, `jetstream`, `outbox/record`, `outbox/relay`,
`inbox/consume`, `inbox/runner` and
[Messaging](https://github.com/Dankosik/nilshift/blob/b105bd9c0859399d4fbaead2fd29c0d55e05dcb5/docs/architecture/messaging.md).

## W7 Optional capabilities

Each row requires a concrete need in addition to the listed dependencies.
Rows are independent unless they touch the same integration surface.
Start with the individual capability. Add Tier 2 only for recurring
ordering or failure handling. Leave product-specific behavior in the
caller. No shared release waits for this wave.

| ID | Trigger and owner | After | Tier 1 then potential Tier 2 | Evidence before adoption |
| --- | --- | --- | --- | --- |
| W7A | Browser sign-in · identity | W3D, W2G, W2E | Browser OIDC and session storage, then login, callback, logout and cleanup assembly | Exercise redirect binding, expiry, revocation and concurrent logout. API credentials and browser sessions remain isolated |
| W7B | Measured repeated public reads · cache | W2A, W2B | Bounded Valkey client, then shared load and invalidation only where saved work is measurable | Compare against the uncached path. Simulate outage, late fill and abandoned readers. Bound source concurrency and keep permission and confirmation reads authoritative |
| W7C | Private attachments · storage | W3A, W2E | Version-aware object adapter, then confirmation and cleanup across object storage and SQL | Lose upload and delete replies. Reconcile exact versions. Revoked access blocks reads and cleanup cannot remove a replacement |
| W7D | Stable paginated reads · resource queries | W3E | Bounded cursor encoding and validation, then query binding if the contract repeats | Change visibility between pages. Reject a cursor for a different scope or filter. Document how a live list differs from a snapshot |
| W7E | Concurrent edits · conditional writes | W3H | Parse native preconditions, then combine revision checks with command recovery only when reusable | Lose a successful reply, commit a later edit and return the earlier authorized receipt. A fresh stale edit fails without advancing the revision |

For W7B the product supplies its freshness tolerance and a measured
baseline. For W7C it defines ownership and orphan policy. For W7D and W7E
it defines ordering, visibility and revision semantics. Keep any capability
without a real consumer deferred. Recheck independent builds and startup
for processes that omit the selected capability.

**Go references.** `identity/browser`, `redis`, `s3store`, `cursor`,
[resource reads](https://github.com/Dankosik/nilshift/blob/b105bd9c0859399d4fbaead2fd29c0d55e05dcb5/docs/architecture/get-and-cursor-pagination.md)
and [conditional editing](https://github.com/Dankosik/nilshift/blob/b105bd9c0859399d4fbaead2fd29c0d55e05dcb5/docs/architecture/conditional-editing.md).
