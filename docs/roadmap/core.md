# Runtime, storage and protected commands

[Roadmap and assignment rules](../roadmap.md) · [Local delivery](delivery.md)

## W2 Runtime and storage

**Promise.** A process can open required resources, refuse traffic when
they cannot serve the operation, finish an admitted write after the caller
leaves and report uncertainty. Schema changes run with separate authority.

### First parallel assignments

The arrows show which results unblock further work. W2G and W2H can
integrate separately. W3B can start alongside the four initial assignments
if someone is available to own the route contract.

```mermaid
flowchart LR
    W1C --> W2A[W2A Lifetime] & W2B[W2B Settings] & W2C[W2C Pool] & W2D[W2D Migrations]
    W2A & W2C --> W2E[W2E Writes]
    W2A --> W2F[W2F Readiness]
    W2A & W2B & W2D --> W2G[W2G Migrator]
    W2B & W2E & W2F --> W2H[W2H Database API]
    W2G & W2H --> W2I[W2I Process tests]
    W2B --> W3A[W3A Outbound HTTP]
    W1C --> W3B[W3B Route contract]
    W2G --> W3C[W3C Receipts] & W4A[W4A Queue decision]
```

| ID | Owner | After | Deliverable | Prove it |
| --- | --- | --- | --- | --- |
| W2A | T1 · process lifetime | W1C | Use native deadlines and bounded task ownership for startup, admission, drain and cleanup. Reserve completion time inside the original budget | Drop a waiter during work. Capacity stays occupied until completion. Partial startup releases acquired resources in reverse order. A stuck task causes bounded failure |
| W2B | T1 · configuration and trust | W1C | Separate reusable strict decoding from HTTP-only settings. Reuse bounded file reads for secrets and explicit client trust. Keep each client responsible for its transport | A one-shot process needs no listener settings. Missing trust, invalid values and special files fail before use. Captured diagnostics contain no input values |
| W2C | T1 · PostgreSQL pool | W1C | Expose native SQLx connections and pool with bounded connect, checkout and statement waits. Keep role, capacity and pool observations explicit | Use disposable PostgreSQL. Exhaust the pool, cancel a checkout, release a connection and run the next query. Observe bounded waits and recovery |
| W2D | T1 · migration primitives | W1C | Apply checksummed append-only inputs on one locked session. Verify history, required constraints, index validity and role grants even on a no-op | Race migrators. Terminate the lock holder. A replacement connection cannot continue the old plan. A fresh run detects drift and can resume from committed history |

W2A owns resource lifetime outside HTTP. W2B owns shared settings and file
handling. W2C owns the pool and queries. W2D works against a dedicated
session and its own SQL fixtures. Agree on native connection types and
timeouts before splitting the work. W2C can use isolated loopback until
W2I proves the integrated trust settings. Keep the existing HTTP path
working while its first non-HTTP consumer appears.

### Composition and failure handling

| ID | Owner | After | Deliverable | Prove it |
| --- | --- | --- | --- | --- |
| W2E | T1 · supervised writes | W2A, W2C | Lend one SQLx transaction. Distinguish confirmed commit, definite rollback and unknown outcome. Discard unusable sessions. Retain the operation identity through supervision | Interrupt BEGIN, reject a deferred constraint, drop the caller during COMMIT, then lose both caller and acknowledgement. Observe durable state separately and surface unresolved work to supervision |
| W2F | T1 · web admission | W2A | Allow bounded dependency readiness checks. Propagate the remaining request budget. Preserve unconditional liveness and the minimal router path | Saturate admission, fail a required check, recover and withdraw. Liveness stays available. A disconnected request cannot release capacity held by a supervised task |
| W2G | T2 · migrator | W2A, W2B, W2D | Assemble one-shot startup, verified database transport, lock, plan, postconditions and process exit. Accept service-owned migration history and selected platform SQL snapshots | Start as the migrator over verified TLS. Fail on wrong identity, lock timeout or drift. Show the runtime role cannot apply DDL. Keep queue SQL absent |
| W2H | T2 · database HTTP runner | W2B, W2E, W2F | Acquire the pool before serving, give the caller a native pool and router, run required checks, drain admitted writes before closing dependencies | Fail startup after pool creation. Revoke a needed grant after startup. Send SIGTERM during a blocked commit. Assert readiness, exit status, drain ordering and final rows |
| W2I | Integration · process tests and artifacts | W2G, W2H | Exercise migrator and API as separate processes. Check client trust, runtime grants and diagnostic fields. Extend independent builds and operating instructions | An invalid server name fails. API has no migration runner. Migrator needs no HTTP listener. Stateless still starts without SQL settings or code. Observe an unknown commit outcome from outside the handler |

**Handoff.** The next service supplies SQL, migrations, required access
checks and transaction contents. It reuses startup, pool, verification,
deadlines, commit classification and shutdown. An unknown result requires
the original identity. W2 supplies no generic replay guarantee.

**References.** [Storage](../decisions/004-storage.md),
[cancellation](../decisions/005-cancellation.md) and
[operations](../decisions/007-operations.md). Compare Go `proc`,
`service/budget`, `regfile`, `secretfile`, `tlsroots`, `postgres`,
`postgres/migrate` and `pgapi`. Revisit the session and acknowledgement
tests in `probes/migrate` and `probes/producer`.

## W3 Protected commands

**Promise.** Check identity and action before protected decoding. Commit a
decision once under contention. Require current authority before exposing
the original result or revealing that the intent differs.

| ID | Owner | After | Deliverable | Prove it |
| --- | --- | --- | --- | --- |
| W3A | T1 · outbound transport | W2B | Configure an established HTTP client for the issuer's allowed destinations, verified TLS, bounded responses and deadlines. Keep provider policy separate | Exercise local TLS, slow responses, wrong trust and a redirect outside the configured authority. Fail without exposing credentials |
| W3B | T1 · route contract | W1C | Bind explicit public or protected policy to method, path, operation ID and scopes. Preserve Axum handlers and problem responses | Fail assembly on missing, ambiguous or drifting bindings. Check method and challenge headers. Use a small contract fixture without a general OpenAPI interpreter |
| W3C | T1 · receipts and SQL | W2G | Scope uniqueness by owner, actor, operation and key. Store versioned intent and recoverable result on the caller's transaction. Read the winner in a subsequent statement after contention | Race real sessions. Check scope isolation, missing uniqueness, unsupported versions and expired evidence. Never turn unreadable proof into permission to repeat |
| W3D | T1 · bearer identity | W3A | Verify API token purpose, trusted issuer, audience, validity and scopes. Support discovery and bounded key refresh for the selected issuer profile | Rotate keys, lose the issuer and exceed the trust window. Reject wrong-purpose tokens. Concurrent unknown keys cannot trigger unbounded refresh |
| W3E | T2 · protected routes | W3B, W3D | Compose authentication, action scope, product authorization and bounded extraction in that order. Make this usable without PostgreSQL | Withhold the body on a real connection. Missing credentials yield a challenge and inadequate permissions yield refusal before decoding. Authorized malformed input reaches the decoder |
| W3F | T2 · command workflow | W2E, W3C | Share replay handling between initial lookup and a lost insert race. Recheck mutable authority inside the winning transaction. Apply the mutation only for the winner | Suppress the commit reply. Same intent recovers one result. Changed intent conflicts only after authorization. Revocation hides both. A rolled-back attempt leaves no receipt |
| W3G | T2 · protected database API | W2H, W3E, W3F | Combine trust, required schema and grant checks with the database runner. Map command outcomes to the wire while retaining direct transaction access | Break each required dependency. Verify readiness and recovery. Confirm a direct business-key operation needs no receipt schema and an authorized replay consumes no new quota |
| W3H | Integration · recovery contract | W2I, W3G | Test the mounted API with separate clients, real roles, visible lock contention and independent snapshots. Document recovery by outcome and retention window | Lose the HTTP reply and database acknowledgement in separate runs. Restart, replay and compare the original decision. Repeat after access loss. Keep key material and payloads out of diagnostics |

**Handoff.** The service decides tenant binding, allowed operations, current
resource access, equivalent intent, response shape and retention. A domain
key can replace receipts when it establishes the same facts. Keep current
resource reads distinct from recovery of a historical response. A timeout
or expired recovery window never justifies inventing a replacement key.

**References.** [Contracts](../decisions/003-contracts.md) and
[storage](../decisions/004-storage.md). Compare Go `identity/bearer`,
`web/routes.go`, `bearerapi`, `idempotency/command`,
`idempotency/httpcommand` and `idempotency/pgproblem`. The Rust HTTP
probe only covers one route and a pinned verification key.
