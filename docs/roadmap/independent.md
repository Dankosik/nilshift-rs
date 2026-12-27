# Independent services and optional capabilities

[Roadmap and assignment rules](../roadmap.md) · [Core tasks](core.md) ·
[Local delivery](delivery.md)

[Go paths and ADRs](../roadmap.md#go-reference) use the pinned revision.
Short paths start at `internal/platform/`. Paths under `tests/`, `docs/`,
`examples/`, `deploy/`, `build/` and `dev/` start at the Go repository root.

## W6 Independent services

These profiles serve independent owners. For a required immediate
answer, use the RPC track. For an independent reaction to a committed fact,
use the event track. Each track can ship independently. Neither depends on
mail. Keep provider credentials and business policy with the responsible
owner.

### RPC and delegated identity

#### W6A · T1 · peer transport

- **After** W2A, W2B
- **Parity** Match exact mTLS peer allowlists, typed unary method binding, message, metadata and stream limits, admission and bounded drain. Generate normal Protobuf wire types.
- **Verify** Refuse ambiguous peers and unauthorized methods before product work. Drain real connections. Preserve capacity through handler completion. A client needs no server key.
- **Go** [`peer/rpctls/tls.go`](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/internal/platform/peer/rpctls/tls.go),
  `peer/server.go`, `peer/peertest/peertest.go`, `peer/auth.go`
- **Tests** [`peer/rpctls/tls_test.go`](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/internal/platform/peer/rpctls/tls_test.go),
  `peer/server_test.go`, `peer/tls_test.go`, `tests/contract/peer_tls_test.go`

#### W6B · T1 · peer outcomes

- **After** W6A
- **Parity** Respect stage reserves once, skip expired calls, distinguish reads and writes and preserve confirmed non-commit evidence. Keep automatic retries and untrusted service configuration disabled.
- **Verify** Replace a peer address and restart. Cut responses before and after dispatch. Confirm only a trustworthy uncommitted outcome permits treating a dispatched write as uncommitted.
- **Go** [`peer/rpcclient/client.go`](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/internal/platform/peer/rpcclient/client.go),
  `peer/outcome.go`
- **Tests** [`peer/rpcclient/client_test.go`](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/internal/platform/peer/rpcclient/client_test.go),
  `peer/outcome_test.go`, `tests/contract/peer_dns_test.go`

#### W6C · T1 · delegation

- **After** W3D
- **Parity** Exchange at the discovered token endpoint for target audience and operation scopes. Bind the authorized client to peer identity and verify delegated user claims independently.
- **Verify** Refuse wrong client, audience, session, expiry and scope. Check oversized or unavailable exchange replies. Never forward raw inbound credentials.
- **Go** [`delegation/exchange.go`](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/internal/platform/delegation/exchange.go),
  `delegation/server.go`
- **Tests** [`delegation/exchange_test.go`](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/internal/platform/delegation/exchange_test.go),
  `identity/bearer/token_test.go`, `tests/authentication/keycloak/delegation_test.go`

#### W6D · T2 · RPC runner

- **After** W6B
- **Parity** Compose method policy, health, admission, telemetry, safe status mapping and shutdown. Keep service-only calls independent of user exchange.
- **Verify** Use generated clients against a separate process. Check readiness, overload, trace isolation, status redaction and shutdown without an identity provider for service-only traffic.
- **Go** [`peer/server.go`](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/internal/platform/peer/server.go),
  `peer/interceptor.go`, `peer/health.go`, `peer/internal/rpcotel/handler.go`,
  `peer/internal/rpcstatus/status.go`
- **Tests** [`peer/internal/rpcotel/handler_test.go`](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/internal/platform/peer/internal/rpcotel/handler_test.go),
  `peer/internal/rpcstatus/status_test.go`, `tests/contract/peer_test.go`

#### W6E · T2 · delegated call

- **After** W6C, W6D
- **Parity** Check scopes before exchange. Isolate metadata, share one budget and capture the outcome on return. On write timeout expose 504 only before dispatch or with confirmed write-outcome=uncommitted, otherwise 500 outcome_unknown.
- **Verify** Refuse service-only credentials on delegated operations. Delay response mapping through token expiry. Test concurrent reads and cancellation after mandatory failure.
- **Go** [`delegation/unary/call.go`](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/internal/platform/delegation/unary/call.go),
  `delegation/http.go`, `delegation/unary/target.go`
- **Tests** [`delegation/unary/unary_test.go`](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/internal/platform/delegation/unary/unary_test.go),
  `delegation/delegation_test.go`

#### W6F · Integration · independent recovery

- **After** W6E, W3H
- **Parity** Verify owner reauthorization and recovery across an independent caller rollout. Preserve original operation identity where recovery requires it.
- **Verify** Disconnect after owner commit. Recover with fresh authority. Revoke access and withhold both response and conflict. Verify no peer call holds a local transaction.
- **Go** [`examples/invitations/rpc/portal.go`](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/examples/invitations/rpc/portal.go),
  `examples/invitations/rpc/server.go`
- **Tests** [`tests/adoption/delegation_adoption_test.go`](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/tests/adoption/delegation_adoption_test.go),
  `examples/invitations/integration/delegation_test.go`

**Handoff.** The product owns method contracts, permitted peers, user
authority, consequences of partial reads and recovery scope. The platform
supplies transport, deadlines, identity handling and outcome classification.

### Durable events and repair

#### W6G · T1 · event contract

- **After** W1C
- **Parity** Preserve the binary CloudEvents profile, Protobuf binding, subject, schema, stable event and causation IDs, revision, timestamps, immutable bytes and matching broker identity.
- **Verify** Compare wire fixtures across readers. Distinguish invalid from unsupported input. Preserve unknown fields, original bytes and trace identity rules. Link the first attempt to its parent and start a linked root for retries and redrive.
- **Go** [`event/event.go`](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/internal/platform/event/event.go),
  `event/header.go`, `event/proto.go`, `event/trace.go`
- **Tests** [`event/event_test.go`](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/internal/platform/event/event_test.go),
  `event/trace_test.go`, `telemetry/correlation/correlation_test.go`

#### W6H · T1 · broker

- **After** W2A, W2B
- **Parity** Match scoped TLS identities, file-backed limits streams and durable pull consumers with explicit ACKs. Verify actual subject, delivery policy, backoff, finite limits and budget on bind.
- **Verify** Use JetStream. Vary consumer settings, saturate storage, pause and reconnect. Verify isolation between publisher and subscriber credentials.
- **Go** [`jetstream/client.go`](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/internal/platform/jetstream/client.go),
  `jetstream/delivery.go`, `deploy/nats/testdata/nats.conf`
- **Tests** [`jetstream/client_test.go`](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/internal/platform/jetstream/client_test.go),
  `tests/integration/jetstream/jetstream_test.go`

#### W6I · T1 · outbox recording

- **After** W6G, W4B
- **Parity** Persist the publication job with the winning mutation. Preserve event ID, encoded bytes, immutable headers, binding and destination through retries.
- **Verify** Roll back and observe no publication. Commit with the broker down. Verify the writer has no broker dependency or publish credential.
- **Go** [`outbox/record/publication.go`](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/internal/platform/outbox/record/publication.go),
  `outbox/record/testdata/publish_event_v1.json`
- **Tests** [`outbox/record/publication_test.go`](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/internal/platform/outbox/record/publication_test.go),
  `tests/messaging/database/platform_boundary_test.go`, `tests/adoption/publication_test.go`

#### W6J · T1 · inbox storage

- **After** W6G, W2E, W2G
- **Parity** Bind logical consumer and event identity to immutable content. Keep stream generation and sequence as evidence. Quarantine conflicts without overwriting the first decision.
- **Verify** Race deliveries. Exact duplicates apply once. Conflicting bytes survive inspection. A rolled-back attempt stays eligible.
- **Go** [`inbox/consume/schema.sql`](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/internal/platform/inbox/consume/schema.sql),
  `inbox/consume/inbox.go`, `inbox/consume/quarantine.go`, `inbox/consume/process.go`
- **Tests** [`inbox/consume/subscriber_test.go`](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/internal/platform/inbox/consume/subscriber_test.go),
  `tests/resilience/subscriber_test.go`

#### W6K · T2 · relay

- **After** W6H, W6I, W4E
- **Parity** Authorize publication where required. Publish outside SQL. Complete only on an acknowledgement for the expected stream with a positive sequence. Keep exhausted jobs visible.
- **Verify** Reject wrong-stream and zero-sequence replies. Lose a valid acknowledgement and republish under the original identity. Inspect bytes, destination and drain behavior.
- **Go** [`outbox/relay/runner.go`](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/internal/platform/outbox/relay/runner.go),
  `outbox/relay/worker.go`, `jetstream/delivery.go`, `outbox/relay/errors.go`
- **Tests** [`outbox/relay/runner_test.go`](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/internal/platform/outbox/relay/runner_test.go),
  `outbox/relay/worker_test.go`, `tests/e2e/messaging_shutdown_test.go`

#### W6L · T2 · subscriber

- **After** W6H, W6J
- **Parity** Commit receipt, effect and required follow-up before confirmed ACK. Distinguish delayed retry, terminal disposition after durable quarantine and no disposition on uncertain commit. Keep a plain subscriber queue-free.
- **Verify** Kill between commit and ACK. Verify one effect after redelivery, no success ACK on uncertainty and durable handling of the last attempt.
- **Go** [`inbox/consume/subscriber.go`](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/internal/platform/inbox/consume/subscriber.go),
  `inbox/runner/runner.go`, `inbox/consume/ready.go`
- **Tests** [`inbox/consume/subscriber_test.go`](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/internal/platform/inbox/consume/subscriber_test.go),
  `inbox/runner/runner_test.go`, `tests/resilience/subscriber_test.go`

#### W6M · T2 · authorized repair

- **After** W6L
- **Parity** Reapply the original quarantined delivery and close the case in one transaction only after matching content and receipt. Preserve authority and audit evidence.
- **Verify** Race authorized repairs. Reject mismatched digest and stale resolution. Interrupt a repair and verify the next safe action.
- **Go** [`inbox/consume/redrive.go`](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/internal/platform/inbox/consume/redrive.go),
  `deploy/sql/inbox_diagnostics.sql`
- **Tests** [`inbox/consume/redrive_test.go`](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/internal/platform/inbox/consume/redrive_test.go),
  `examples/messaging/audit/integration/redrive/redrive_test.go`

#### W6N · Integration · restore and release

- **After** W6K, W6M, W4H
- **Parity** Restore producer, broker and consumer separately. Preserve retry trace links and retained proof. Define pause points and operator steps for each gap.
- **Verify** Exercise duplicate publication, broker generation change and a consumer restored behind acknowledged progress. Stop automatic repair where history is insufficient.
- **Go** [`docs/operations/restore.md`](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/docs/operations/restore.md)
- **Tests** [`tests/e2e/messaging_processes_test.go`](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/tests/e2e/messaging_processes_test.go),
  `tests/e2e/messaging_readiness_test.go`,
  `tests/messaging/database/outbox_diagnostics_test.go`,
  `examples/invitations/integration/broker_restore_test.go`,
  `examples/invitations/integration/producer_restore_test.go`

W6G and W6H can start together. W6I and W6J own separate stores. W6K
and W6L can proceed in parallel. W6N joins relay and subscriber for an
end-to-end recovery claim. Include W4B and W4D when a subscriber owes a
local job. An ordinary subscriber needs neither producer nor relay access.

**Handoff.** Products own fact meaning, destination, logical subscriber
identity, ordering, gap policy, compensation and approval to repair. There
is no cross-store atomic commit. Retention covers replay, repair and
restore windows chosen by the owners.

## W7 Optional capabilities

Each profile is optional for an adopting binary. W7A through W7D are
part of the platform parity target. A team may schedule them independently
of W6. W7E verifies that a domain-specific operation can still use the
underlying components. Keep the product rules in the caller.

### W7A · T1 and T2 · browser sign-in

- **After** W3D, W2G, W2E
- **Parity** Match PKCE, state, nonce, protected cookies, origin checks, session expiry, account binding, rotation and local, SSO and backchannel logout. Persist opaque sessions without OAuth tokens.
- **Verify** Race callback reuse across replicas. Read session status without extending idle time. Recheck account authority, operate during issuer outage, revoke and clean expired sessions.
- **Go** [`identity/browser/auth.go`](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/internal/platform/identity/browser/auth.go),
  `identity/browser/store.go`, `identity/browser/cleanup.go`, `identity/browser/schema.sql`,
  `identity/bearer/oidc.go`, `identity/browser/cookies.go`, `identity/browser/grant_app.sql`,
  `identity/browser/server.go`
- **Tests** [`tests/authentication/login_test.go`](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/tests/authentication/login_test.go),
  `tests/authentication/logout_test.go`, `tests/authentication/session_test.go`,
  `tests/authentication/keycloak/browser_test.go`, `identity/bearer/oidc_test.go`,
  `identity/browser/server_test.go`

### W7B · T1 · optional display cache

- **After** W2A, W2B
- **Parity** Provide a direct TLS Valkey client with pinned credentials, bounded capacity and one attempt. Keep read sharing, invalidation and freshness policy with the service.
- **Verify** Test absent configuration, outage and late fill. Keep readiness independent. Verify authoritative reads bypass stale work. Use the Go display caller to check the boundary.
- **Go** [`redis/client.go`](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/internal/platform/redis/client.go),
  `deploy/valkey.conf`, `examples/notes/internal/display/display.go`
- **Tests** [`redis/client_test.go`](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/internal/platform/redis/client_test.go),
  `tests/adoption/cache_test.go`, `tests/integration/testdata/probe/cache_test.go`

### W7C · T1 · private object storage

- **After** W2B
- **Parity** Preserve explicit trust and credentials, bucket versioning, non-null exact version identity, bounded readback, size and SHA-256 verification. Keep access and orphan rules with the owner.
- **Verify** Lose a write reply, replace an object, read by version and reject size or digest drift. Recovery must not act on a newer replacement.
- **Go** [`s3store/store.go`](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/internal/platform/s3store/store.go),
  `s3store/verified.go`
- **Tests** [`s3store/store_test.go`](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/internal/platform/s3store/store_test.go),
  `s3store/verified_test.go`, `tests/integration/seaweed/store_test.go`,
  `examples/attachments/integration/restore_test.go`, `s3store/example_test.go`

### W7D · T1 · cursor pagination

- **After** W1C
- **Parity** Bind opaque authenticated cursors to query and scope. Preserve expiry across pages, composite positions, replica handoff and key rotation. Recheck access on each page.
- **Verify** Reject tampering, lossy positions, expiry and changed scope or filters. Distinguish invalid_cursor from empty results. A live list provides no snapshot guarantee.
- **Go** [`cursor/cursor.go`](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/internal/platform/cursor/cursor.go),
  `web/problem.go`, `docs/architecture/get-and-cursor-pagination.md`
- **Tests** [`cursor/cursor_test.go`](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/internal/platform/cursor/cursor_test.go)

### W7E · Integration · conditional writes

- **After** W3H
- **Parity** Preserve the reviewed revision separately from operation identity. Retain the native transaction escape path. Revision policy belongs to the service.
- **Verify** Recover an earlier authorized edit after a later save. Distinguish 409 version_conflict from 422 idempotency_payload_mismatch. Revocation hides the outcome. Use a transaction fixture only.
- **Go** [`examples/notes/internal/notes/rename.go`](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/examples/notes/internal/notes/rename.go),
  `web/problem.go`, `docs/architecture/conditional-editing.md`
- **Tests** [`tests/integration/testdata/probe/edits_test.go`](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/tests/integration/testdata/probe/edits_test.go)

For W7B the product supplies its freshness tolerance and a measured
baseline. For W7C it defines ownership and orphan policy. For W7D and W7E
it defines ordering, visibility and revision semantics. Recheck independent builds and startup
for processes that omit the selected capability.
