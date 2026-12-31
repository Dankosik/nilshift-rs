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

The Rust [one-shot test](../../tests/process/tests/storage.rs) combines
[process lifetime](../../platform/bricks/proc/README.md),
[settings](../../platform/bricks/config/README.md),
[trust roots](../../platform/bricks/tls/README.md#client-trust),
[PostgreSQL](../../platform/bricks/postgres/README.md) and
[migrations](../../platform/bricks/migrate/README.md). Run `just test-storage`
for the real database checks. The current connection profile requires
isolated loopback. W2I still needs to establish exclusive database trust
and SCRAM enforcement before password disclosure. Queue upgrades use a
session-bound callback. Qualification of the queue driver remains in W4.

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
    W1C & W2A & W2B --> W1G[W1G Managed HTTP]
    W2C & W2D --> W2K[W2K Role checks]
    W1G & W2E & W2F & W2K --> W2H[W2H Database API]
    W2H & W2G --> W2L[W2L Public reader]
    W1F & W2G & W2H --> W2I[W2I Process tests]
    W2I --> W2J[W2J Online upgrades]
    W2B --> W3A[W3A Issuer transport]
    W1C --> W3B[W3B Route contract]
    W2G --> W3C[W3C Receipts] & W4A[W4A Queue decision]
```

#### W2A · T1 · process lifetime

- **After** W1C
- **Parity** Keep one lifecycle owner for preparation, admission, drain and bounded cleanup. Track autonomous users. Preserve startup failure through cleanup and prioritize unfinished work over shutdown errors.
- **Verify** Cancel during partial startup. Race a nested drain timeout with cleanup and a stuck user. Keep dependencies live until the last user exits or the process fails.
- **Go** [`proc/scope.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/proc/scope.go),
  `service/budget/operation.go`, `proc/report.go`, `service/budget/write.go`
- **Tests** [`proc/scope_test.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/proc/scope_test.go),
  `service/budget/operation_test.go`, `pgapi/run_test.go`, `service/budget/write_test.go`

#### W2B · T1 · configuration and trust

- **After** W1C
- **Parity** Separate strict settings from HTTP-only fields. Preserve exact field matching, bounded regular-file reads, secret handling, explicit roots and safe field-level diagnostics.
- **Verify** Start a one-shot command without listener settings. Fail before use on bad trust, duplicate input or a FIFO. Keep paths, values and raw errors private.
- **Go** [`service/load.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/service/load.go),
  `service/configerr/error.go`, `secretfile/secret.go`, `tlsroots/roots.go`,
  `regfile/regfile.go`, `service/strict/strict.go`
- **Tests** [`service/config_test.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/service/config_test.go),
  `service/strict/strict_test.go`, `regfile/regfile_unix_test.go`, `secretfile/secret_test.go`,
  `tlsroots/roots_test.go`, `regfile/regfile_test.go`, `service/configerr/error_test.go`

#### W2C · T1 · PostgreSQL pool

- **After** W1C
- **Parity** Exercise pools per purpose and role before use. Verify TLS, SCRAM, target, schema and session identity on connection. Bound each wait. Recheck cancellation on checkout, transaction start and release.
- **Verify** Exhaust a pool, cancel checkout, change grants after opening and recover without leaking a session. Reject standbys for authoritative reads and writable operations on a read-only primary.
- **Go** [`postgres/pool.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/postgres/pool.go),
  `postgres/diagnostics.go`, `deploy/postgres.sql`, `postgres/budget.go`, `postgres/access.go`
- **Tests** [`postgres/pool_test.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/postgres/pool_test.go),
  `postgres/diagnostics_test.go`, `postgres/budget_test.go`

#### W2D · T1 · migration primitives

- **After** W1C
- **Parity** Hold one verified session without rotation through history, queue changes, SQL and postconditions. Require an exact applied prefix, checksums and filenames even on a no-op run.
- **Verify** Terminate a lock holder. A replacement cannot resume its plan. Remove one checksum or the entire ledger after applying SQL. Require operator recovery. Never backfill missing evidence automatically.
- **Go** [`postgres/migrate/migrate.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/postgres/migrate/migrate.go),
  `postgres/migrate/history.go`, `postgres/migrate/verify.go`, `postgres/migrate/privileges.go`,
  `postgres/migrate/table.go`, `postgres/migrate/profiles.go`
- **Tests** [`tests/messaging/database/migration_test.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/tests/messaging/database/migration_test.go),
  `postgres/migrate/verify_test.go`, `tests/messaging/database/table_test.go`

W2A owns resource lifetime outside HTTP. W2B owns shared settings and file
handling. W2C owns the pool and queries. W2D works against a dedicated
session and its own SQL fixtures. Agree on native connection types and
timeouts before splitting the work. W2C can use isolated loopback until
W2I proves the integrated trust settings. Keep the existing HTTP path
working while its first non-HTTP consumer appears.

### Composition and failure handling

#### W2E · T1 · supervised writes

- **After** W2A, W2C
- **Parity** Borrow one native transaction and avoid a second checkout. Preserve confirmed decisions across late cancellation. Distinguish certain rollback from unknown commit even on observer failure or panic.
- **Verify** Interrupt BEGIN and rollback, reject a deferred constraint and lose COMMIT acknowledgement with no waiter. Inspect durable state and the next checkout. Never turn late cancellation into an automatic retry.
- **Go** [`postgres/transaction.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/postgres/transaction.go),
  `postgres/postgrestest/gate.go`
- **Tests** [`postgres/transaction_test.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/postgres/transaction_test.go),
  `postgres/write_test.go`, `tests/messaging/database/database_test.go`

#### W2F · T1 · web admission

- **After** W2A, W1E
- **Parity** Share one deadline across trust, pool and current operation checks. Recheck withdrawal before success. Keep liveness independent. Preserve the Rust ADR 007 saturation policy pending explicit reconciliation with Go.
- **Verify** Compare full capacity in both implementations. Rust stays ready under transient saturation while Go rejects the probe. Both reject new overloaded work and withdraw on drain. Revoke a required grant mid-run.
- **Go** [`web/server.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/web/server.go),
  `web/request.go`
- **Tests** [`web/server_test.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/web/server_test.go),
  `web/serve_test.go`, `tests/contract/protected_test.go`

#### W2G · T2 · migrator

- **After** W2A, W2B, W2D
- **Parity** Report roles, ordered snapshots, queue selection and named postconditions offline. Validate SQL with the engine and lint transaction control separately. Keep release checks stricter than readiness.
- **Verify** Migrate without runtime CONNECT. Reject extra PUBLIC grants, unlogged storage, wrong column precision and invalid conflict targets. Rerun with no pending SQL. Check structured output and redacted errors.
- **Go** [`postgres/migrate/migrate.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/postgres/migrate/migrate.go),
  `postgres/migrate/sources.go`, `postgres/migrate/diagnostics.go`
- **Tests** [`postgres/migrate/migrate_test.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/postgres/migrate/migrate_test.go),
  `tests/contract/migrations_source_test.go`, `tests/adoption/cluster_test.go`,
  `tests/messaging/database/migration_diagnostics_test.go`,
  `tests/messaging/database/profiles_test.go`

#### W2K · T1 · storage checks and role profiles

- **After** W2C, W2D
- **Parity** Separate connection identity, startup shape and current access. Check ownership and exact grants for restricted tables on release. Support app, worker, webhook, restricted reader and maintenance authority. Plan writes without execution, check projections and locks separately.
- **Verify** Run zero-row reads including filter and join columns. Reject excess table and column grants, grant options and unintended readers on a repeat migration. Explicit primary-only reads can survive write disablement and still see revocations. Verify no standby admission.
- **Go** [`postgres/checks.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/postgres/checks.go),
  `postgres/privileges.go`, `postgres/operator.go`, `postgres/reader.go`, `docs/operations/reader.md`
- **Tests** [`postgres/checks_test.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/postgres/checks_test.go),
  `tests/messaging/database/standby_test.go`, `tests/messaging/database/provision_test.go`

#### W2H · T2 · database HTTP runner

- **After** W1G, W2E, W2F, W2K
- **Parity** Prepare local secrets, credentials and budgets before opening a pool. Select role explicitly, check schema before access and repeat current access on readiness. Finish users before telemetry and pool cleanup.
- **Verify** Fail after pool creation, revoke a grant during service and send SIGTERM during a blocked commit. Assert readiness, shutdown order, exit status and durable state.
- **Go** [`pgapi/run.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/pgapi/run.go),
  `bearerapi/run.go`, `pgapi/command.go`, `pgapi/profile.go`
- **Tests** [`pgapi/run_test.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/pgapi/run_test.go),
  `tests/integration/invitations/integration/lifecycle_test.go`, `pgapi/command_test.go`

#### W2L · T2 · public projection reader

- **After** W2H, W2G
- **Parity** Serve one declared view with reader-only privileges and verified HTTPS. Keep custom application server builders from silently selecting reader authority.
- **Verify** Start with only the projection grant. Reject extra rights or inaccessible columns. Prove no writes, queue access or migration rights. Revoke access without reconnecting.
- **Go** [`pgapi/profile.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/pgapi/profile.go),
  `postgres/reader.go`, `docs/operations/reader.md`
- **Tests** [`pgapi/command_test.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/pgapi/command_test.go),
  `tests/adoption/timetable_test.go`

#### W2I · Integration · process tests and artifacts

- **After** W2G, W2H, W1F
- **Parity** Isolate provisioner, migrator, application, worker, reader and procedure-specific maintenance roles. Test the roles each profile actually uses. Keep verification helpers out of product builds.
- **Verify** Run API and migrator separately. Reject wrong server identity and excess privileges. Inspect binaries for forbidden DDL or HTTP paths. Recheck standalone without SQL.
- **Go** [`postgres/postgrestest/writes.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/postgres/postgrestest/writes.go),
  `postgres/postgrestest/postgrestest.go`, `postgres/postgrestest/cluster.go`,
  `postgres/postgrestest/docker.go`, `postgres/postgrestest/local.go`
- **Tests** [`tests/integration/testdata/probe/postgres_test.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/tests/integration/testdata/probe/postgres_test.go),
  `tests/integration/testdata/probe/process_test.go`, `tests/adoption/data_test.go`,
  `tests/messaging/database/database_test.go`, `tests/adoption/local_postgres_test.go`

#### W2J · Integration · online upgrades

- **After** W2I
- **Parity** Keep the default migration lock wait below the serving wait (25 ms versus 75 ms at this revision). Allow a deliberate maintenance override. Expand before switching writers and preserve old readers.
- **Verify** Queue DDL behind a held lock with a live reader. Verify the migration yields and the reader progresses. Exercise interrupted upgrades, adjacent versions and forward repair.
- **Go** [`postgres/pool.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/postgres/pool.go),
  `docs/decisions/011-postgres.md`
- **Tests** [`postgres/pool_test.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/postgres/pool_test.go),
  `tests/integration/testdata/probe/upgrade_test.go`,
  `tests/integration/invitations/integration/recovery_test.go`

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
- **Parity** Require unambiguous exact issuer and key-set discovery fields. Validate endpoints required by the selected profile before use. Keep TLS, bounded reads, proxy and refresh policy independent of provider HTTP.
- **Verify** Exercise custom issuer paths, ambient proxy settings, redirects, slow endpoints and oversized responses. Cancellation and shutdown interrupt provider reads.
- **Go** [`identity/bearer/transport.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/identity/bearer/transport.go),
  `identity/bearer/discovery.go`
- **Tests** [`identity/bearer/trust_test.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/identity/bearer/trust_test.go),
  `endpoint/endpoint_test.go`

### W3B · T1 · route contract

- **After** W1C
- **Parity** Bind unique operation IDs across mounted documents and exact nonempty scope policies for protected routes. Match every document independently. Keep public routes and owner extensions separate.
- **Verify** Fail on duplicate operation IDs across documents and missing or inconsistent policies. Reject ambiguous raw queries before binding. Compare public and protected problem mapping.
- **Go** [`web/routes.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/web/routes.go),
  `web/actor.go`, `examples/invitations/api/openapi.yaml`
- **Tests** [`web/routes_test.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/web/routes_test.go),
  `tests/contract/protected_test.go`, `web/actor_test.go`

### W3C · T1 · receipts and SQL

- **After** W2G
- **Parity** Elect one scoped winner, then read a competing commit in a subsequent statement. Require durable logged storage, validated constraints, immediate uniqueness, insert plan and lookup access. Preserve versioned intent and response.
- **Verify** Race real sessions. Reject non-durable or unreadable proof. Revoke recording and replay grants separately. Keep lookup-only recovery possible where authorized.
- **Go** [`idempotency/schema.sql`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/idempotency/schema.sql),
  `idempotency/receipt.go`, `idempotency/json.go`, `idempotency/schema/receipt.go`,
  `idempotency/command/checks.go`
- **Tests** [`idempotency/receipt_test.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/idempotency/receipt_test.go),
  `tests/messaging/database/platform_boundary_test.go`, `idempotency/json_test.go`,
  `idempotency/schema/receipt_test.go`,
  `tests/integration/invitations/integration/command_checks_test.go`

### W3D · T1 · bearer identity

- **After** W3A
- **Parity** Verify purpose, client, one audience, issuer and numeric dates including fractional precision. Pin an asymmetric algorithm by default. Require per-key metadata when allowing several. Share bounded refresh and trust age.
- **Verify** Test duplicate metadata, ambiguous keys, rotation and concurrent misses. Confirmed absence rejects credentials. An unavailable refresh leaves a miss unconfirmed. Verify cold recovery.
- **Go** [`identity/bearer/trust.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/identity/bearer/trust.go),
  `identity/bearer/token.go`, `identity/bearer/keys.go`,
  `identity/bearer/bearertest/bearertest.go`, `identity/bearer/claims.go`,
  `identity/bearer/profile.go`, `identity/identitytest/browser.go`,
  `identity/identitytest/provider.go`
- **Tests** [`identity/bearer/bearer_test.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/identity/bearer/bearer_test.go),
  `identity/bearer/token_test.go`, `identity/bearer/trust_test.go`,
  `tests/authentication/keycloak/rotation_test.go`, `identity/bearer/profile_test.go`

### W3E · T2 · protected routes

- **After** W3B, W3D, W1E
- **Parity** Mount a protected HTTP process without SQL. Verify trust before listen and during readiness. Check every scope then the exact policy instance before parameters, key or body. Support a distinct service-wide gate where configured.
- **Verify** Withhold upload. Require 401 with challenge or 403 before decoding. Reject a policy from another operation even with equal scopes. Authorized malformed input reaches validation. Check no-store.
- **Go** [`web/actor.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/web/actor.go),
  `web/routes.go`, `identity/bearer/bearer.go`, `idempotency/httpcommand/json.go`,
  `bearerhttp/run.go`, `internal/trustassembly/trust.go`,
  `identity/bearer/bearertest/bearertest.go`, `identity/bearer/bearertest/routes.go`,
  `identity/bearer/bearertest/write.go`
- **Tests** [`idempotency/httpcommand/policy_test.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/idempotency/httpcommand/policy_test.go),
  `tests/contract/protected_test.go`, `bearerhttp/run_test.go`,
  `internal/trustassembly/trust_test.go`

### W3F · T2 · command workflow

- **After** W2E, W3C
- **Parity** Offer typed JSON and explicit command paths. Validate scope before lookup. Permit authorization before intent decode when required. Reuse replay after a lost insert race, apply only the winner and return the actual saved result.
- **Verify** Serialize mutable permission changes with the winning write. Race revocation both ways. Test lost commit reply and changed intent after revocation. Failed writes leave no receipt and replay needs no new quota or live peer.
- **Go** [`idempotency/command/command.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/idempotency/command/command.go),
  `tests/integration/invitations/internal/svc/create.go`,
  `tests/integration/invitations/internal/svc/replay.go`, `idempotency/outcome.go`,
  `idempotency/command/json.go`, `idempotency/command/observe.go`,
  `examples/invitations/invite.go`
- **Tests** [`idempotency/command/command_test.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/idempotency/command/command_test.go),
  `tests/adoption/protected_write_test.go`, `examples/invitations/integration/invite_test.go`,
  `tests/integration/notes/integration/revocation_test.go`

### W3G · T2 · protected database API

- **After** W2H, W3E, W3F
- **Parity** Compose trust, schema and current access checks. For receipt commands accept one quoted nonzero UUID. Preserve 409 idempotency_in_progress, 422 idempotency_payload_mismatch and 500 outcome_unknown.
- **Verify** Break each required dependency. Verify readiness, response precedence and exact problem codes. A direct business-key operation needs no receipt schema.
- **Go** [`bearerapi/run.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/bearerapi/run.go),
  `bearerapi/checks.go`, `idempotency/pgproblem/problem.go`, `web/problem.go`,
  `idempotency/httpcommand/key.go`
- **Tests** [`bearerapi/run_test.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/bearerapi/run_test.go),
  `idempotency/key_test.go`, `idempotency/pgproblem/problem_test.go`,
  `idempotency/httpcommand/key_test.go`

### W3I · Integration · wire contracts

- **After** W3B
- **Parity** Generate derived wire bindings deterministically. Keep public and protected profiles separate. Check current bindings in the repository. Adopters compare supported releases and preserve removed Protobuf names and tags.
- **Verify** Regenerate outside the checkout. Exercise a typed client against a mounted operation, detect stale output and keep Node tooling out of Rust runtime builds.
- **Go** [`dev/generate/main.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/dev/generate/main.go),
  `docs/decisions/004-contracts.md`
- **Tests** [`dev/generate/main_test.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/dev/generate/main_test.go),
  `tests/adoption/bindings_test.go`, `tests/adoption/library_adoption_test.go`

### W3H · Integration · recovery contract

- **After** W2I, W3G, W3I
- **Parity** Prove contention, missing replies and authorized lookup across rollout. Preserve an accepted resource link and its status through pauses and cleanup. Hide raw keys and payloads in diagnostics.
- **Verify** Lose HTTP and commit replies separately. Restart under the original identity. Pause admission and retain replay, reads and completion. Stop automatic recovery after revocation or an uncertain replay window.
- **Go** [`web/webtest/reply.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/internal/platform/web/webtest/reply.go),
  `postgres/postgrestest/gate.go`, `deploy/sql/request_receipt_by_op_ref.sql`
- **Tests** [`tests/adoption/invitations_rollout_test.go`](https://github.com/Dankosik/nilshift/blob/66c70edb07c8420c98d508d651708c6d6256e720/tests/adoption/invitations_rollout_test.go),
  `web/webtest/reply_test.go`, `tests/adoption/protected_write_test.go`,
  `tests/integration/invitations/integration/recovery_test.go`

**Handoff.** The service decides tenant binding, allowed operations, current
resource access, equivalent intent, response shape and retention. A domain
key can replace receipts when it establishes the same facts. Keep current
resource reads distinct from recovery of a historical response. A timeout
or expired recovery window never justifies inventing a replacement key.

**References.** [Contracts](../decisions/003-contracts.md) and
[storage](../decisions/004-storage.md). The Rust HTTP
probe only covers one route and a pinned verification key.
