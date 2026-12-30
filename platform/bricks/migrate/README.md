# PostgreSQL migrations

Use this brick in a one-shot migrator with its own login. The service supplies
the database owner, embedded SQL snapshots, named checks and any queue upgrade.
Keep schema changes out of serving processes. See [ADR 004](../../../docs/decisions/004-storage.md).

```rust
let plan = migrate::Plan::new(
    "orders",
    &[migrate::File {
        filename: "00001_orders.sql",
        sql: include_str!("migrations/00001_orders.sql"),
    }],
    &[migrate::Check {
        name: "orders.permissions",
        sql: include_str!("verify.sql"),
    }],
)?;
let applied = plan.run(connection, deadline).await?;
```

Give the plan a fresh, verified `sqlx::PgConnection` from
`postgres::Config::connect_migrator` and the same absolute Tokio deadline.
The opener owns TLS, SCRAM and role verification. The plan checks the database,
login, active role, search path and writable primary before taking the session
lock. Use a direct or session-affine connection. A transaction pooler can
change the backend while the plan still owns the same client socket.

## What goes into a release

- Name files `00001_example.sql` with distinct positive five-digit versions.
  The plan orders them by version. Append higher versions and preserve all
  released names and bytes. Never include explicit transaction control.
  Release tooling must lint transaction control and validate SQL separately.
- Use a transaction by default. To build an index concurrently, put
  `-- no-transaction` at byte zero on its own first line. Supply a single
  idempotent statement such as `CREATE INDEX CONCURRENTLY IF NOT EXISTS`.
  The service owns repeat safety and a check for the exact index definition.
- For queue changes, use `plan.run_with_queue(connection, deadline, upgrade)`.
  The async function borrows the locked connection exclusively. It must use
  that session for all queue changes, maintain its own ledger, finish its
  transactions and leave the session settings intact. Queue selection, checking
  existing queue evidence when disabling a profile, and provider qualification
  belong to the queue integration.
- Supply checks for the service schema, constraints and exact runtime grants.
  Checks run in one read-only repeatable-read transaction, even when no SQL
  is pending. Each must return exactly one row containing only the Boolean
  `true`. The built-in `app_indexes` check rejects invalid indexes before queue
  work and again after service SQL.

## Inspection and recovery

On a fresh installation both `app` and `migrations` must be empty. The plan
creates `migrations.applied_versions` with an initial version zero and the
SQLx ledger `migrations._sqlx_migrations`. Each history transaction records
the ordered version, exact filename in `description` and SQLx SHA-384 checksum
together. Transactional SQL commits in that same transaction. The two tables
must agree with the same prefix before any queue or service work and with
the full release before success.

Nontransactional SQL runs first on the locked session. An interruption can
leave a new index without a history entry. Inspect its definition and validity
before rerunning the identical file. A matching name alone can hide a different
definition. If a failed build left an invalid index, drop it concurrently and
correct the cause first. The plan refuses invalid indexes on entry. A fresh
run executes any unrecorded statement again before recording its version.

The plan checks the absolute deadline again before committing the initial
ledger transaction and each file transaction. On failure, `Failure.applied`
counts only confirmed history commits in this run.
A deadline, dropped future or lost session can leave further outcomes unknown.
Stop. Confirm the lock is free, compare both histories with the released
artifacts, and inspect actual objects and the queue ledger. Recover missing
evidence from verified backups under operator control. Never fill gaps from
the incoming package. After repair, start a new plan with a fresh verified
session. Protect both histories and backups together. If every trace of the
installation is erased, local checks cannot distinguish it from a new database.

Run `cargo test --locked -p migrate --test plan` for offline checks and
`just test-storage` for the disposable PostgreSQL fixture.
