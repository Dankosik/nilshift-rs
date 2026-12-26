# ADR 004 · Service-owned PostgreSQL and serialized upgrades

**Accepted.** Use PostgreSQL, parameterized SQL and native SQLx transactions. A service owns its schema, statement semantics and constraints. A local command borrows a single transaction. No second checkout or remote effect belongs inside it.

## Concurrency

Elect a writer with a unique database constraint that covers the real business or request identity. Target that constraint in conflict handling so loss of uniqueness prevents the operation. Under Read Committed, a competing insert may see a conflict outside its statement snapshot. [Read the winner in a subsequent statement](https://www.postgresql.org/docs/current/transaction-iso.html#XACT-READ-COMMITTED).

A replay record must bind scope, original intent and recoverable result. Recheck access before exposing either the result or a mismatch. A business key is sufficient when it already proves the same facts. Decide independently what prevents two distinct intents from exhausting the same resource.

## Schema release

Separate provisioner, migrator, application and worker privileges. Apply append-only, checksummed service migrations in a dedicated executable. Snapshot selected platform SQL into service history before release. Leave a dependency's own migration ledger with its standard tool. Verify schema, required uniqueness, index validity and role access on every run, including a no-op.

Keep one [session lock](https://www.postgresql.org/docs/current/explicit-locking.html#ADVISORY-LOCKS) through the whole plan, including queue upgrades. A one-connection pool can still replace its session. Once the first connection is lost, stop the plan, inspect durable state and restart under a new lock. This requires a direct or session-affine connection.

## Consequences

SQLx runtime queries keep normal builds independent of a live database. Prove them with real role-specific tests. Allow checked macros when the adopter also maintains their offline metadata. Revisit if a transaction pooler or a queue implementation cannot meet the session requirement.

[Decision register](README.md)
