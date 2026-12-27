# Runtime, storage and protected commands

[Roadmap and assignment rules](../roadmap.md) · [Local delivery](delivery.md)

[Go paths and ADRs](../roadmap.md#go-reference) use the pinned revision.
Short paths start at `internal/platform/`. Paths under `tests/`, `docs/`,
`examples/`, `deploy/`, `build/` and `dev/` start at the Go repository root.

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
    W1C --> W1D[W1D Telemetry] & W1E[W1E HTTP]
    W1D & W1E --> W1F[W1F Portable checks]
    W2A & W1E --> W2F[W2F Readiness]
    W2A & W2B & W2D --> W2G[W2G Migrator]
    W2B & W2E & W2F --> W2H[W2H Database API]
    W1F & W2G & W2H --> W2I[W2I Process tests]
    W2I --> W2J[W2J Online upgrades]
    W2B --> W3A[W3A Issuer transport]
    W1C --> W3B[W3B Route contract]
    W2G --> W3C[W3C Receipts] & W4A[W4A Queue decision]
```

#### W2A · T1 · process lifetime

- **After** W1C
- **Parity** Bound startup, admission, drain and cleanup. Reserve completion time inside the original deadline. Track work independently of the caller with native task ownership.
- **Verify** Drop a waiter during work. Capacity stays occupied until completion. Partial startup releases acquired resources in reverse order. A stuck task causes bounded failure.
- **Go** [`proc/scope.go`](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/internal/platform/proc/scope.go),
  `service/budget/operation.go`
- **Tests** [`proc/scope_test.go`](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/internal/platform/proc/scope_test.go),
  `service/budget/operation_test.go`, `pgapi/run_test.go`

#### W2B · T1 · configuration and trust

- **After** W1C
- **Parity** Separate strict settings from HTTP-only fields. Preserve exact field matching, bounded regular-file reads, secret handling, explicit roots and safe field-level diagnostics.
- **Verify** Start a one-shot command without listener settings. Fail before use on bad trust, duplicate input or a FIFO. Keep paths, values and raw errors private.
- **Go** [`service/load.go`](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/internal/platform/service/load.go),
  `service/configerr/error.go`, `secretfile/secret.go`, `tlsroots/roots.go`,
  `regfile/regfile.go`, `service/strict/strict.go`
- **Tests** [`service/config_test.go`](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/internal/platform/service/config_test.go),
  `service/strict/strict_test.go`, `regfile/regfile_unix_test.go`, `secretfile/secret_test.go`,
  `tlsroots/roots_test.go`, `regfile/regfile_test.go`, `service/config_unix_test.go`,
  `service/configerr/error_test.go`

#### W2C · T1 · PostgreSQL pool

- **After** W1C
- **Parity** Use native SQLx pools per owner, purpose and role. Verify database, schema, writability, role and grants, TLS and SCRAM, isolate ambient settings and bound connection, checkout, statement, lock and idle-transaction waits.
- **Verify** Exhaust a role-specific pool, cancel checkout and recover. Refuse wrong role, database and trust. Verify pool signals with a live server in W2I.
- **Go** [`postgres/pool.go`](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/internal/platform/postgres/pool.go),
  `postgres/diagnostics.go`, `deploy/postgres.sql`
- **Tests** [`postgres/pool_test.go`](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/internal/platform/postgres/pool_test.go),
  `postgres/pool_unix_test.go`, `postgres/diagnostics_test.go`

#### W2D · T1 · migration primitives

- **After** W1C
- **Parity** Hold one session lock across checksummed history, ordered migrations and postconditions. Detect historical changes, invalid indexes, missing uniqueness and grant drift on no-op runs.
- **Verify** Race migrators. Terminate the lock holder. A replacement cannot continue the old plan. A fresh run resumes from durable history. Refuse ambiguous checksum backfill.
- **Go** [`postgres/migrate/migrate.go`](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/internal/platform/postgres/migrate/migrate.go),
  `postgres/migrate/history.go`, `postgres/migrate/verify.go`, `postgres/migrate/privileges.go`
- **Tests** [`postgres/migrate/history_test.go`](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/internal/platform/postgres/migrate/history_test.go),
  `tests/messaging/database/migration_test.go`, `postgres/migrate/verify_test.go`

W2A owns resource lifetime outside HTTP. W2B owns shared settings and file
handling. W2C owns the pool and queries. W2D works against a dedicated
session and its own SQL fixtures. Agree on native connection types and
timeouts before splitting the work. W2C can use isolated loopback until
W2I proves the integrated trust settings. Keep the existing HTTP path
working while its first non-HTTP consumer appears.

### Composition and failure handling

#### W2E · T1 · supervised writes

- **After** W2A, W2C
- **Parity** Lend one native transaction and avoid a second checkout. Preserve confirmed commit, definite rollback and unknown outcome through mapping, supervision and telemetry. Discard unusable sessions.
- **Verify** Interrupt BEGIN, reject a deferred constraint and drop the caller during COMMIT. Lose both waiter and acknowledgement. Observe durable state separately and retain the original operation identity.
- **Go** [`postgres/transaction.go`](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/internal/platform/postgres/transaction.go),
  `postgres/postgrestest/gate.go`
- **Tests** [`postgres/transaction_test.go`](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/internal/platform/postgres/transaction_test.go),
  `postgres/write_test.go`, `tests/messaging/database/database_test.go`,
  `postgres/postgrestest/gate_test.go`

#### W2F · T1 · web admission

- **After** W2A, W1E
- **Parity** Bound dependency readiness checks and pass the remaining budget to handlers. Keep liveness outside auth and admission. Exclude optional telemetry and cache.
- **Verify** Saturate admission, revoke access, recover and withdraw. Liveness stays available. Disconnecting cannot release capacity held by a supervised task.
- **Go** [`web/server.go`](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/internal/platform/web/server.go)
- **Tests** [`web/server_test.go`](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/internal/platform/web/server_test.go),
  `web/serve_test.go`, `tests/contract/protected_test.go`

#### W2G · T2 · migrator

- **After** W2A, W2B, W2D
- **Parity** Provide an offline plan with roles, ordered snapshots and queue selection. Keep structured reports separate from diagnostics. Run verified one-shot migrations without runtime DDL authority.
- **Verify** Read the plan without credentials. Apply with verified TLS, fail on drift or lock expiry, deny application DDL and omit queue schema when unused.
- **Go** [`postgres/migrate/migrate.go`](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/internal/platform/postgres/migrate/migrate.go),
  `postgres/migrate/sources.go`
- **Tests** [`postgres/migrate/migrate_test.go`](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/internal/platform/postgres/migrate/migrate_test.go),
  `tests/contract/migrations_source_test.go`, `tests/adoption/cluster_test.go`

#### W2H · T2 · database HTTP runner

- **After** W2B, W2E, W2F
- **Parity** Acquire the pool before serving. Pass a native pool to the router. Drain users before cleanup, flush signals while pool observations exist, then unregister and close. On drain failure keep live dependencies intact until process exit.
- **Verify** Fail after pool creation, revoke a grant during service and send SIGTERM during a blocked commit. Assert readiness, shutdown order, exit status and durable state.
- **Go** [`pgapi/run.go`](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/internal/platform/pgapi/run.go),
  `bearerapi/run.go`
- **Tests** [`pgapi/run_test.go`](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/internal/platform/pgapi/run_test.go),
  `examples/invitations/integration/lifecycle_test.go`

#### W2I · Integration · process tests and artifacts

- **After** W2G, W2H, W1F
- **Parity** Isolate provisioner, migrator, application and worker authority. Match process diagnostics, lost acknowledgements and independent build profiles.
- **Verify** Run API and migrator separately. Reject wrong server identity and excess privileges. Inspect binaries for forbidden DDL or HTTP paths. Recheck standalone without SQL.
- **Go** [`postgres/postgrestest/writes.go`](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/internal/platform/postgres/postgrestest/writes.go),
  `postgres/postgrestest/postgrestest.go`
- **Tests** [`tests/integration/testdata/probe/postgres_test.go`](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/tests/integration/testdata/probe/postgres_test.go),
  `tests/integration/testdata/probe/process_test.go`, `tests/adoption/data_test.go`,
  `tests/messaging/database/database_test.go`

#### W2J · Integration · online upgrades

- **After** W2I
- **Parity** Keep the default migration lock wait below the serving wait (25 ms versus 75 ms at this revision). Allow a deliberate maintenance override. Expand before switching writers and preserve old readers.
- **Verify** Queue DDL behind a held lock with a live reader. Verify the migration yields and the reader progresses. Exercise interrupted upgrades, adjacent versions and forward repair.
- **Go** [`postgres/pool.go`](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/internal/platform/postgres/pool.go),
  `docs/decisions/011-postgres.md`
- **Tests** [`postgres/pool_test.go`](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/internal/platform/postgres/pool_test.go),
  `tests/integration/testdata/probe/upgrade_test.go`,
  `examples/invitations/integration/recovery_test.go`

**Handoff.** The next service supplies SQL, migrations, required access
checks and transaction contents. It reuses startup, pool, verification,
deadlines, commit classification and shutdown. An unknown result requires
the original identity. W2 supplies no generic replay guarantee.

**References.** [Storage](../decisions/004-storage.md),
[cancellation](../decisions/005-cancellation.md) and
[operations](../decisions/007-operations.md). Revisit the session and acknowledgement
tests in `probes/migrate` and `probes/producer`.

## W3 Protected commands

**Promise.** Check identity and action before protected decoding. Commit a
decision once under contention. Require current authority before exposing
the original result or revealing that the intent differs.

### W3A · T1 · issuer transport

- **After** W2B
- **Parity** Isolate issuer discovery from general provider HTTP. Validate canonical issuer, advertised endpoints and trust snapshot, with TLS 1.3, explicit trust choice and bounded headers, body and time.
- **Verify** Exercise custom issuer paths, ambient proxy settings, redirects, slow endpoints and oversized responses. Cancellation and shutdown interrupt provider reads.
- **Go** [`identity/bearer/transport.go`](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/internal/platform/identity/bearer/transport.go),
  `identity/bearer/discovery.go`
- **Tests** [`identity/bearer/trust_test.go`](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/internal/platform/identity/bearer/trust_test.go),
  `endpoint/endpoint_test.go`

### W3B · T1 · route contract

- **After** W1C
- **Parity** Bind method, path, operation ID and explicit access policy from OpenAPI. Preserve distinct route profiles and a single response owner.
- **Verify** Fail assembly on unbound, ambiguous or mismatched scopes and unexpected anonymous alternatives. Check method and challenge headers on mounted routes.
- **Go** [`web/routes.go`](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/internal/platform/web/routes.go),
  `web/actor.go`, `examples/invitations/api/openapi.yaml`
- **Tests** [`web/routes_test.go`](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/internal/platform/web/routes_test.go),
  `tests/contract/protected_test.go`

### W3C · T1 · receipts and SQL

- **After** W2G
- **Parity** Scope uniqueness by owner, actor, operation and key. Store versioned intent and result on the borrowed transaction. Use a subsequent statement to read a racing winner.
- **Verify** Race real sessions. Check scope isolation, missing uniqueness, unsupported versions and expired evidence. Unreadable proof cannot authorize repetition.
- **Go** [`idempotency/schema.sql`](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/internal/platform/idempotency/schema.sql),
  `idempotency/receipt.go`
- **Tests** [`idempotency/receipt_test.go`](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/internal/platform/idempotency/receipt_test.go),
  `tests/messaging/database/platform_boundary_test.go`

### W3D · T1 · bearer identity

- **After** W3A
- **Parity** Match discovery, explicit asymmetric algorithm profiles, issuer, audience, purpose, validity, skew and scope checks. Share bounded key refresh and preserve outage versus invalid-credential outcomes.
- **Verify** Rotate signing keys, coalesce concurrent misses, lose the issuer and exceed the trust window. Reject login tokens and wrong audiences. Verify cold recovery and readiness.
- **Go** [`identity/bearer/trust.go`](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/internal/platform/identity/bearer/trust.go),
  `identity/bearer/token.go`, `identity/bearer/keys.go`,
  `identity/bearer/bearertest/bearertest.go`, `identity/bearer/claims.go`,
  `identity/bearer/profile.go`
- **Tests** [`identity/bearer/bearer_test.go`](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/internal/platform/identity/bearer/bearer_test.go),
  `identity/bearer/token_test.go`, `identity/bearer/trust_test.go`,
  `tests/authentication/keycloak/rotation_test.go`, `identity/bearer/profile_test.go`

### W3E · T2 · protected routes

- **After** W3B, W3D, W1E
- **Parity** Compose verified TLS, identity, operation-specific scope and actor checks before binding parameters, key or body. Keep route protection usable without SQL.
- **Verify** Withhold upload. Require 401 with challenge or 403 before decoding. Reject a policy from another operation even with equal scopes. Authorized malformed input reaches validation. Check no-store.
- **Go** [`web/actor.go`](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/internal/platform/web/actor.go),
  `web/routes.go`, `identity/bearer/bearer.go`, `idempotency/httpcommand/json.go`
- **Tests** [`idempotency/httpcommand/policy_test.go`](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/internal/platform/idempotency/httpcommand/policy_test.go),
  `tests/contract/protected_test.go`

### W3F · T2 · command workflow

- **After** W2E, W3C
- **Parity** Use the same authorized replay path for lookup and a lost insert race. Recheck mutable authority inside the winning transaction. Only the winner applies changes.
- **Verify** Lose a commit reply. Recover the decision, then try changed intent. Revocation hides the result and conflict. Failed writes leave no receipt. Replay needs no new quota or live peer.
- **Go** [`idempotency/command/command.go`](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/internal/platform/idempotency/command/command.go),
  `examples/invitations/internal/svc/create.go`, `examples/invitations/internal/svc/replay.go`,
  `idempotency/outcome.go`
- **Tests** [`idempotency/command/command_test.go`](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/internal/platform/idempotency/command/command_test.go),
  `tests/adoption/invitations_recovery_test.go`

### W3G · T2 · protected database API

- **After** W2H, W3E, W3F
- **Parity** Compose trust, schema and current access checks. For receipt commands accept one quoted nonzero UUID. Preserve 409 idempotency_in_progress, 422 idempotency_payload_mismatch and 500 outcome_unknown.
- **Verify** Break each required dependency. Verify readiness, response precedence and exact problem codes. A direct business-key operation needs no receipt schema.
- **Go** [`bearerapi/run.go`](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/internal/platform/bearerapi/run.go),
  `bearerapi/checks.go`, `idempotency/key.go`, `idempotency/pgproblem/problem.go`,
  `web/problem.go`
- **Tests** [`bearerapi/checks_test.go`](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/internal/platform/bearerapi/checks_test.go),
  `bearerapi/run_test.go`, `idempotency/key_test.go`, `idempotency/pgproblem/problem_test.go`

### W3I · Integration · wire contracts

- **After** W3B
- **Parity** Keep OpenAPI as source. Generate only derived bindings. Preserve profile-specific routes, deterministic regeneration, breaking-change checks and optional typed frontend verification.
- **Verify** Regenerate twice outside the checkout. Exercise a typed client against a mounted operation and detect incompatible changes. Keep client tooling out of Rust runtime builds.
- **Go** [`dev/generate/main.go`](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/dev/generate/main.go),
  `docs/decisions/004-contracts.md`
- **Tests** [`dev/generate/main_test.go`](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/dev/generate/main_test.go),
  `tests/adoption/bindings_test.go`, `tests/adoption/library_adoption_test.go`

### W3H · Integration · recovery contract

- **After** W2I, W3G, W3I
- **Parity** Prove contention, missing replies, rollout and operator lookup through real processes. Retain recovery identity without disclosing raw keys or payloads in diagnostics.
- **Verify** Lose HTTP and commit replies separately. Restart and compare the durable decision. Repeat after access loss. Test overlapping revisions and the point where automatic recovery must stop.
- **Go** [`web/webtest/reply.go`](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/internal/platform/web/webtest/reply.go),
  `postgres/postgrestest/gate.go`, `deploy/sql/request_receipt_by_op_ref.sql`
- **Tests** [`tests/adoption/invitations_recovery_test.go`](https://github.com/Dankosik/nilshift/blob/ee1a5a1d61b76964de4fe7dc9333278fedc84f7d/tests/adoption/invitations_recovery_test.go),
  `tests/adoption/invitations_rollout_test.go`, `web/webtest/reply_test.go`

**Handoff.** The service decides tenant binding, allowed operations, current
resource access, equivalent intent, response shape and retention. A domain
key can replace receipts when it establishes the same facts. Keep current
resource reads distinct from recovery of a historical response. A timeout
or expired recovery window never justifies inventing a replacement key.

**References.** [Contracts](../decisions/003-contracts.md) and
[storage](../decisions/004-storage.md). The Rust HTTP
probe only covers one route and a pinned verification key.
