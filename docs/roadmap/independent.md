# Independent services and optional capabilities

[Roadmap and assignment rules](../roadmap.md) · [Core tasks](core.md) ·
[Local delivery](delivery.md)

[Go paths and ADRs](../roadmap.md#go-reference) use the pinned revision.
Short paths start at `internal/platform/`. Paths under `tests/`, `docs/`,
`examples/`, `deploy/`, `build/` and `dev/` start at the Go repository root.

## W6 Independent services

These profiles serve independent owners. For a required immediate
answer, use the RPC track. For an independent reaction to a committed fact,
use the event track. Each track can ship independently. Only the W6R mail adapter depends on
mail. Keep provider credentials and business policy with the responsible
owner.

### RPC and delegated identity

#### W6A · T1 · peer transport

- **After** W2A, W2B
- **Parity** Verify exact workload identity at handshake. Bound unary decoding, metadata, streams and messages. Require method grants before application interceptors and handlers. Keep service and delegated identities distinct.
- **Verify** Exercise unsupported certificates, ambiguous peers and unregistered methods. Malformed bounded RPC input may fail before method policy. No unauthorized call reaches product code.
- **Go** [`peer/rpctls/tls.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/peer/rpctls/tls.go),
  `peer/server.go`, `peer/peertest/peertest.go`, `peer/auth.go`, `peer/listener_other.go`,
  `peer/listener_unix.go`, `peer/serve.go`
- **Tests** [`peer/rpctls/tls_test.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/peer/rpctls/tls_test.go),
  `peer/server_test.go`, `peer/tls_test.go`, `tests/contract/peer_tls_test.go`,
  `peer/listener_unix_test.go`, `peer/registration_test.go`

#### W6B · T1 · peer outcomes

- **After** W6A
- **Parity** Respect stage reserves once, skip expired calls, distinguish reads and writes and preserve confirmed non-commit evidence. Disable automatic retries and untrusted service configuration.
- **Verify** Replace a peer address and restart. Cut responses before and after dispatch. Confirm only a trustworthy uncommitted outcome permits treating a dispatched write as uncommitted.
- **Go** [`peer/rpcclient/client.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/peer/rpcclient/client.go),
  `peer/outcome.go`
- **Tests** [`peer/rpcclient/client_test.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/peer/rpcclient/client_test.go),
  `peer/outcome_test.go`, `tests/contract/peer_dns_test.go`

#### W6C · T1 · delegation

- **After** W3D
- **Parity** Exchange for a fixed audience and exact required scopes. Bind client to approved peer. Check returned subject, session and lifetime against the original. Keep provider refusal distinct from outage.
- **Verify** Reject scope expansion, wrong client, user or session and longer expiry. Preserve reauthentication versus denial. Check missing token endpoint before traffic.
- **Go** [`delegation/exchange.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/delegation/exchange.go),
  `delegation/server.go`
- **Tests** [`delegation/exchange_test.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/delegation/exchange_test.go),
  `identity/bearer/token_test.go`, `tests/authentication/keycloak/delegation_test.go`

#### W6D · T2 · RPC runner

- **After** W6B
- **Parity** Compose typed service registration and grants before listening. Own peer readiness, bounded transport drain and safe status mapping. Attach required and optional peer clients separately. Keep service-only RPC independent of user identity.
- **Verify** Use generated clients against a separate process. Check readiness, overload, trace isolation, status redaction and shutdown without an identity provider for service-only traffic.
- **Go** [`peer/server.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/peer/server.go),
  `peer/interceptor.go`, `peer/health.go`, `peer/internal/rpcotel/handler.go`,
  `peer/internal/rpcstatus/status.go`, `peerapi/server.go`, `peerclient/client.go`
- **Tests** [`peer/internal/rpcotel/handler_test.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/peer/internal/rpcotel/handler_test.go),
  `peer/internal/rpcstatus/status_test.go`, `tests/contract/peer_test.go`,
  `peerapi/server_test.go`, `peerclient/client_test.go`

#### W6E · T2 · delegated call

- **After** W6C, W6D
- **Parity** Share one budget through exchange and dispatch. Preserve a completed decision. Only verified pre-dispatch failure or one trusted uncommitted trailer can prove an unexecuted write on timeout.
- **Verify** Reject duplicate or contradictory trailers. Map a known write timeout to 504, unexplained post-dispatch failure to 500 outcome_unknown. Recheck expiry without overwriting an established decision.
- **Go** [`delegation/unary/call.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/delegation/unary/call.go),
  `delegation/unary/target.go`, `delegation/unary/http.go`, `delegation/unary/policy.go`,
  `docs/architecture/delegated-commands.md`
- **Tests** [`delegation/unary/unary_test.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/delegation/unary/unary_test.go),
  `delegation/delegation_test.go`, `delegation/unary/http_test.go`

#### W6O · T2 · database RPC

- **After** W6D, W2K, W2E
- **Parity** Own service-only RPC startup, pool, access checks and drain without HTTP or user exchange. Translate database outcomes at the owner boundary.
- **Verify** Deny access before serving, change grants after startup and interrupt a write. Report one trusted rollback indication only when proven.
- **Go** [`pgpeer/command.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/pgpeer/command.go),
  `pgpeer/run.go`, `pgrpc/errors.go`
- **Tests** [`pgpeer/command_test.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/pgpeer/command_test.go),
  `pgpeer/run_test.go`, `pgrpc/errors_test.go`, `tests/messaging/database/peer_test.go`

#### W6P · T2 · delegated owner

- **After** W6O, W6C
- **Parity** Bind caller workload, client ID and nonempty per-method scopes. Separate health grants from delegated methods. Reuse direct command identity and current permissions.
- **Verify** Reject inconsistent grants across workloads, test service-only health and verify revocation before exposing a saved result.
- **Go** [`delegatedrpc/run.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/delegatedrpc/run.go)
- **Tests** [`delegatedrpc/run_test.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/delegatedrpc/run_test.go),
  `tests/integration/booking/rpc/rpc_test.go`

#### W6Q · T2 · HTTPS portal

- **After** W3E, W6E
- **Parity** Expose only the shared contract. Fix owner, trust, exchange endpoint and audience before serving. Keep owner-only extensions, database and broker rights out of the portal.
- **Verify** Probe required peers, exclude optional reads, refuse unexpected queries before binding and normalize command keys. Show owner-only methods remain unreachable.
- **Go** [`delegation/portal/portal.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/delegation/portal/portal.go),
  `docs/architecture/delegated-portals.md`
- **Tests** [`delegation/portal/portal_test.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/delegation/portal/portal_test.go),
  `tests/adoption/delegation_adoption_test.go`

#### W6F · Integration · independent recovery

- **After** W6P, W6Q, W3H
- **Parity** Verify owner reauthorization and recovery across an independent caller rollout. Preserve original operation identity where recovery requires it.
- **Verify** Disconnect after owner commit. Recover with fresh authority. Revoke access and withhold both response and conflict. Verify no peer call holds a local transaction.
- **Go** [`tests/integration/booking/rpc/portal/portal.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/tests/integration/booking/rpc/portal/portal.go),
  `tests/integration/booking/rpc/server.go`
- **Tests** [`tests/adoption/delegation_adoption_test.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/tests/adoption/delegation_adoption_test.go),
  `tests/integration/booking/integration/delegation_test.go`

**Handoff.** The product owns method contracts, permitted peers, user
authority, consequences of partial reads and recovery scope. The platform
supplies transport, deadlines, identity handling and outcome classification.

### Durable events and repair

#### W6G · T1 · event contract

- **After** W1C
- **Parity** Use the shared Protobuf Envelope and one payload contract per versioned subject. Match the actual subject, UUIDv7 identity, entity, revision, causation and occurrence time. Preserve original bytes and digest. Headers carry broker deduplication and trace context.
- **Verify** Exercise mismatched subject, invalid identity and unsupported payload. Replay exactly the original bytes. Link first delivery to its parent and new retry traces to retained context.
- **Go** [`event/event.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/event/event.go),
  `event/api/nilshift/event/v1/event.proto`, `event/buf.gen.yaml`, `event/contract.go`,
  `event/event.pb.go`
- **Tests** [`event/event_test.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/event/event_test.go),
  `telemetry/correlation/correlation_test.go`, `event/contract_test.go`,
  `tests/integration/loyalty/compatibility_test.go`

#### W6H · T1 · broker

- **After** W2A, W2B
- **Parity** Match scoped TLS identities, file-backed limits streams and durable pull consumers with explicit ACKs. Verify actual subject, delivery policy, backoff, finite limits and budget on bind.
- **Verify** Use JetStream. Vary consumer settings, saturate storage, pause and reconnect. Verify isolation between publisher and subscriber credentials.
- **Go** [`jetstream/client.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/jetstream/client.go),
  `jetstream/delivery.go`, `deploy/nats/testdata/nats.conf`
- **Tests** [`jetstream/client_test.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/jetstream/client_test.go),
  `tests/integration/jetstream/jetstream_test.go`, `jetstream/delivery_test.go`

#### W6I · T1 · outbox recording

- **After** W6G, W4B
- **Parity** Bind the destination stream, original envelope bytes, identity and job to the deciding transaction. Store the publication reference alongside facts that require it. Keep broker clients out of producers.
- **Verify** Roll back and observe no publication. Commit with the broker down. Verify the writer has no broker dependency or publish credential.
- **Go** [`outbox/record/publication.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/outbox/record/publication.go),
  `outbox/record/route.go`, `outbox/outboxjob/attach.go`
- **Tests** [`outbox/record/publication_test.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/outbox/record/publication_test.go),
  `tests/messaging/database/platform_boundary_test.go`, `tests/adoption/publication_test.go`,
  `outbox/outboxjob/attach_test.go`, `tests/adoption/outbox_test.go`

#### W6J · T1 · inbox storage

- **After** W6G, W2E, W2G
- **Parity** Bind logical consumer and event identity to immutable content. Keep stream generation and sequence as evidence. Quarantine conflicts without overwriting the first decision.
- **Verify** Race deliveries. Exact duplicates apply once. Conflicting bytes survive inspection. A rolled-back attempt stays eligible.
- **Go** [`inbox/consume/schema.sql`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/inbox/consume/schema.sql),
  `inbox/consume/inbox.go`, `inbox/consume/quarantine.go`, `inbox/consume/process.go`
- **Tests** [`inbox/consume/subscriber_test.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/inbox/consume/subscriber_test.go),
  `tests/messaging/audit/consumer/delivery_test.go`

#### W6K · T2 · relay

- **After** W6H, W6I, W4E
- **Parity** Attach a publisher to the worker. Validate stream and payload contract before publishing or reviving a job. Compare retained binding for authoritative facts. Require expected stream and positive ACK sequence.
- **Verify** Test changed bindings, wrong routes, late completions and lost acknowledgement. Keep unconfirmed work visible and retry transient reads with original bytes.
- **Go** [`outbox/relay/worker.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/outbox/relay/worker.go),
  `jetstream/delivery.go`, `outbox/relay/errors.go`, `outbox/relay/attach.go`,
  `outbox/relay/verify.go`
- **Tests** [`outbox/relay/worker_test.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/outbox/relay/worker_test.go),
  `tests/e2e/messaging_shutdown_test.go`, `outbox/relay/verify_test.go`,
  `tests/integration/invitations/integration/relay_runner_test.go`

#### W6L · T2 · subscriber

- **After** W6H, W6J
- **Parity** Bind a logical consumer to its handler. Commit receipt, effect and required work before ACK. Retry missing predecessors with a repair path. Quarantine before terminal acknowledgement. Avoid disposition on uncertain commit.
- **Verify** Kill between commit and ACK. Test duplicates, contrary facts and finite delivery exhaustion. Plain subscribers require no queue. Probe only after the iterator opens.
- **Go** [`inbox/consume/subscriber.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/inbox/consume/subscriber.go),
  `inbox/runner/runner.go`, `inbox/consume/ready.go`, `inbox/consume/metrics.go`
- **Tests** [`inbox/consume/subscriber_test.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/inbox/consume/subscriber_test.go),
  `inbox/runner/runner_test.go`, `inbox/consume/ready_test.go`,
  `tests/integration/invitations/integration/subscriber_readiness_test.go`

#### W6M · T2 · authorized repair

- **After** W6L
- **Parity** Bind redrive to the right consumer, original envelope and receipt. Require extra effect or job checks where receipts cannot establish the decision. Resolve atomically.
- **Verify** Reject another handler for the same subject and conflicting effect evidence even on duplicate receipt. Race two repairs and interrupt one transaction.
- **Go** [`inbox/consume/redrive.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/inbox/consume/redrive.go),
  `deploy/sql/inbox_diagnostics.sql`
- **Tests** [`tests/messaging/audit/redrive/redrive_test.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/tests/messaging/audit/redrive/redrive_test.go),
  `tests/integration/inventory/integration/redrive_test.go`

#### W6N · Integration · restore and release

- **After** W6K, W6M, W4H
- **Parity** Check independent restores and mixed releases against actual effects. A successful decode or ACK can still record the wrong decision. Preserve compatible readers and recovery evidence.
- **Verify** Compare old and new readers on retained and new events. Redeliver and inspect both effect and receipt. Check broker generation change and consumer restore behind acknowledged progress.
- **Go** [`docs/operations/restore.md`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/docs/operations/restore.md)
- **Tests** [`tests/messaging/database/outbox_diagnostics_test.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/tests/messaging/database/outbox_diagnostics_test.go),
  `tests/integration/invitations/integration/broker_restore_test.go`,
  `tests/integration/invitations/integration/producer_restore_test.go`,
  `tests/integration/loyalty/delivery_test.go`, `tests/e2e/messaging_test.go`

#### W6R · T2 · subscriber mail

- **After** W6L, W6B, W5D, W5J
- **Parity** Commit delivery and job with the inbox decision. Resolve the authorized recipient over a bounded peer call outside SQL. Derive expiry from event time and preserve original source identity.
- **Verify** Reorder events and revoke access before sending. Verify existing obligations during redrive, including missing pending jobs and completed deliveries whose jobs expired.
- **Go** [`inboxmail/delivery.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/inboxmail/delivery.go),
  `resendremote/command.go`
- **Tests** [`inboxmail/delivery_test.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/inboxmail/delivery_test.go),
  `resendremote/command_test.go`,
  `tests/integration/invitations/integration/event_mail_recovery_test.go`

W6G and W6H can start together. W6I and W6J own separate stores. W6K
and W6L can proceed in parallel. W6N joins relay and subscriber for an
end-to-end recovery claim. Include W4B and W4D when a subscriber owes a
local job. An ordinary subscriber needs neither producer nor relay access.

**Handoff.** Products own fact meaning, destination, logical subscriber
identity, ordering, gap policy, compensation and approval to repair. There
is no cross-store atomic commit. Retention covers replay, repair and
restore windows chosen by the owners.

## W7 Optional capabilities

Each profile is independently selectable. W7A covers browser access,
W7B and W7G–H cover shared reads, W7C and W7I–J cover private files,
W7D–F cover resource operations and W7K–L cover bounded reports.
Queue-free or storage-free profiles must remain usable independently.

### W7A · T1 and T2 · browser sign-in

- **After** W3D, W2H, W2G
- **Parity** Run a managed browser profile with PKCE, sealed single-use attempts, origin checks, opaque session hashes and session-specific revocation. Keep pending attempts and provider revocations separate. Persist no OAuth tokens.
- **Verify** Race login, replacement and local, SSO or backchannel logout across replicas. Reject duplicate cookies. Session status cannot extend idle expiry. Verify issuer outage, key overlap and revocation retention through rollback.
- **Go** [`identity/browser/auth.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/identity/browser/auth.go),
  `identity/browser/store.go`, `identity/browser/cleanup.go`, `identity/browser/schema.sql`,
  `identity/bearer/oidc.go`, `identity/browser/cookies.go`, `identity/browser/grant_app.sql`,
  `identity/browser/server.go`, `browserapi/config.go`, `browserapi/site.go`,
  `identity/browser/login.go`, `identity/browser/logout.go`, `identity/browser/openapi.yaml`
- **Tests** [`tests/authentication/login_test.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/tests/authentication/login_test.go),
  `tests/authentication/logout_test.go`, `tests/authentication/session_test.go`,
  `tests/authentication/keycloak/browser_test.go`, `identity/bearer/oidc_test.go`,
  `identity/browser/server_test.go`, `browserapi/site_test.go`,
  `tests/adoption/browser_test.go`

### W7B · T1 · optional display cache

- **After** W2A, W2B
- **Parity** Keep a direct TLS Valkey client with pinned credentials, deadlines and one attempt per command. Invalid settings block startup. Optional remote outages do not block authoritative work.
- **Verify** Exercise offline startup, refusal, cancellation and credential changes. Verify no cache access on commit, replay or current confirmation.
- **Go** [`redis/client.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/redis/client.go),
  `deploy/valkey.conf`, `tests/integration/notes/internal/display/display.go`
- **Tests** [`redis/client_test.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/redis/client_test.go),
  `tests/adoption/cache_test.go`, `tests/integration/testdata/probe/cache_test.go`

### W7C · T1 · private object storage

- **After** W2B
- **Parity** Target a private never-versioned bucket with a unique, never reused opaque key per revision. Create only if absent. Verify collisions and reads by key, size and digest. Bound error and acknowledgement bodies independently.
- **Verify** Race conditional creates, lose a reply and retry identical bytes. Refuse mismatches without overwrite or deletion. Test provider enforcement separately. Isolate an old versioned installation through migration and restore.
- **Go** [`s3store/store.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/s3store/store.go),
  `s3store/verified.go`, `docs/architecture/attachments.md`
- **Tests** [`s3store/store_test.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/s3store/store_test.go),
  `s3store/verified_test.go`, `tests/integration/seaweed/store_test.go`,
  `tests/integration/attachments/integration/restore_test.go`,
  `tests/integration/attachments/integration/upgrade_test.go`

### W7D · T1 · cursor pagination

- **After** W1C
- **Parity** Bind opaque positions to query and scope. Check token expiry, composite ordering, replica handoff and key rotation. Authorize each page independently.
- **Verify** Reject tampering, lossy positions, expiry and changed scope or filters. Distinguish invalid_cursor from empty results. A live list provides no snapshot guarantee.
- **Go** [`cursor/cursor.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/cursor/cursor.go),
  `web/problem.go`, `docs/architecture/get-and-cursor-pagination.md`
- **Tests** [`cursor/cursor_test.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/cursor/cursor_test.go)

### W7E · Integration · conditional writes

- **After** W3H
- **Parity** Preserve the reviewed revision separately from operation identity. Retain the native transaction escape path. Revision policy belongs to the service.
- **Verify** Recover an earlier authorized edit after a later save. Distinguish 409 version_conflict from 422 idempotency_payload_mismatch. Revocation hides the outcome. Use a transaction fixture only.
- **Go** [`tests/integration/notes/internal/notes/rename.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/tests/integration/notes/internal/notes/rename.go),
  `web/problem.go`, `docs/architecture/conditional-editing.md`
- **Tests** [`tests/integration/testdata/probe/edits_test.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/tests/integration/testdata/probe/edits_test.go)

### W7F · T2 · list traversal

- **After** W7D, W3E
- **Parity** Validate raw query cardinality before binding. Apply visibility and stable ordering before limits. Fetch one extra visible row and resume after the last delivered item.
- **Verify** Reject malformed continuations without restarting. Delete the anchor row, revoke access to the next item and resume on a different replica. Keep snapshots separate.
- **Go** [`pagination/page.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/pagination/page.go)
- **Tests** [`pagination/page_test.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/pagination/page_test.go),
  `tests/integration/booking/integration/pages_test.go`,
  `tests/integration/booking/integration/replicas_test.go`

### W7G · T1 and T2 · shared reads

- **After** W2A
- **Parity** Coalesce equivalent normalized, immutable reads per replica. Bound participants per view and work per source. Readers leave independently. Recheck delivery authority for results, errors and absence. Join all outstanding work at shutdown.
- **Verify** Cancel every waiter, race two types on the same key and revoke one reader. Verify source capacity and drain without importing database or cache drivers.
- **Go** [`sharedread/projection.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/sharedread/projection.go),
  `sharedread/signals.go`, `sharedread/source.go`, `sharedread/view.go`
- **Tests** [`sharedread/view_test.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/sharedread/view_test.go),
  `tests/integration/notes/integration/testdata/notes/shared_test.go`

### W7H · T2 · SQL and Valkey views

- **After** W7G, W7B, W2H
- **Parity** Share one source limit per pool with reserved capacity. Bind optional Valkey lookup, load and fill to one budget. Validate identity. Permit one fill on miss or invalid copy and only a direct read on lookup failure.
- **Verify** Compare overlapping reads with cache disabled, unavailable and healthy. A hit never renews TTL. Exercise late fills, independent authorization, source saturation and fresh reads bypassing shared loads.
- **Go** [`pgview/attach.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/pgview/attach.go),
  `valkeyview/client.go`, `valkeyview/signals.go`
- **Tests** [`pgview/attach_test.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/pgview/attach_test.go),
  `valkeyview/cache_test.go`, `valkeyview/client_test.go`, `valkeyview/export_test.go`,
  `tests/adoption/museum_valkey_test.go`, `tests/adoption/museum_display_test.go`

### W7I · T2 · private file transfer

- **After** W7C, W2H, W1E
- **Parity** Reserve key, nonempty length and digest. Authorize before transfer and again under lock even on mismatch. Keep storage outside SQL. Verify and reauthorize downloads before sending headers, including HEAD.
- **Verify** Revoke during upload and download. Reject changed keys on replay. Keep database status and replay available while storage is down. Check final write reserves and lowered admission.
- **Go** [`fileflow/files.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/fileflow/files.go)
- **Tests** [`fileflow/files_test.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/fileflow/files_test.go),
  `tests/integration/attachments/integration/download_test.go`,
  `tests/integration/attachments/integration/access_test.go`

### W7J · T2 · file cleanup

- **After** W7C, W4E, W4I
- **Parity** Default off. Preview without writes or object calls. Commit irreversible expiry before deletion. Schedule retry before releasing each claim. Restrict cleanup to terminal keys and keep revisiting late uploads.
- **Verify** Stop after uncertain expiry. Exercise a stale claim, denied delete, lost reply and upload completing after successful deletion. Verify recurring cleanup and independent restore fencing.
- **Go** [`filecleanup/worker.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/filecleanup/worker.go),
  `docs/architecture/attachments.md`
- **Tests** [`filecleanup/worker_internal_test.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/filecleanup/worker_internal_test.go),
  `filecleanup/worker_test.go`, `tests/integration/attachments/integration/cleanup_test.go`

### W7K · T2 · bounded export acceptance

- **After** W3F, W4F
- **Parity** Commit owner, command receipt, filter, lifetime, export run, generation job and required related work atomically. Preserve stored input and original acceptance through admission changes.
- **Verify** Reject excess export grants on migration rerun. Fail related enqueue. Revoke access on replay and race equivalent commands. Verify one run and no repeated work. Enforce expiry before cleanup while retaining the decision.
- **Go** [`exportjob/attach.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/exportjob/attach.go),
  `exportjob/command.go`, `exportjob/migrate/migrate.go`, `exportjob/profile.go`,
  `exportjob/read.go`, `exportjob/schema.sql`, `exportjob/schema/privileges.go`,
  `docs/architecture/exports.md`
- **Tests** [`exportjob/command_test.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/exportjob/command_test.go),
  `exportjob/migrate/migrate_test.go`, `exportjob/profile_test.go`,
  `exportjob/schema/privileges_test.go`, `tests/adoption/testdata/shipping/statements_test.go`,
  `tests/integration/tickets/integration/storage_test.go`

### W7L · T2 · export generation and recovery

- **After** W7K, W4I, W4K
- **Parity** Bound output from a consistent read-only snapshot or retained revision. Relock grants and fence stale attempts at publication. Reconcile and clean up without discarding history.
- **Verify** Compete with rescue and revocation. Require an audited decision and matching exhausted generation attempt to reopen unpublished work. Preserve run, input, expiry and related jobs. Never reopen an expired success.
- **Go** [`exportworker/generate.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/exportworker/generate.go),
  `exportworker/postgres.go`, `exportworker/reconcile.go`, `exportworker/register.go`,
  `exportworker/retry.go`, `exportworker/snapshot.go`, `deploy/sql/export_runs.sql`
- **Tests** [`exportworker/register_test.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/exportworker/register_test.go),
  `exportworker/snapshot_test.go`, `tests/integration/jobs/export_retry_test.go`,
  `tests/integration/tickets/integration/publish/fencing_test.go`

**Handoff.** Services own visibility, edit conflicts, projection identity,
freshness tolerance, file eligibility and report contents. Measure overlap
before enabling sharing and reuse before enabling caching. Separate file
expiry, export snapshots and browser revocation use their own evidence.
Recheck builds and startup for binaries omitting each capability.
