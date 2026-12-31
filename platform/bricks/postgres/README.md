# PostgreSQL sessions

Use one native SQLx pool per process, role and purpose. A service supplies its
owner name, address, database, login, validated password, trust roots and
timeouts. Prepare the password with `config::read_secret` and the
trust bundle with `tls::load_roots` before connecting. The database must match
the owner. Keep `PG*` variables out of the environment.

If startup reports `configuration_invalid component=postgres field=environment`,
remove inherited `PG*` variables. SQLx 0.9.1 still reads `PGOPTIONS` in
`new_without_pgpass()` and appends the configured options to it.

Pass the pool size to `open_pool(owner, purpose, max_connections, deadline, cancel)`.
`connect_migrator(owner, deadline, cancel)` opens one direct connection.

| Entry point | Login suffix | Required primary |
| --- | --- | --- |
| `Config::open_pool` with `Purpose::Application` | `_app` | Writable |
| `Purpose::AuthoritativeRead` | `_app` | May be read-only |
| `Purpose::Worker` | `_worker` | Writable |
| `Purpose::Webhook` | `_webhook` | Writable |
| `Config::connect_migrator` | `_migrator` | Writable, one direct connection |

Pool opening exercises a session. Every new backend passes [the session
check](src/session.sql) before use, including a replacement after a disconnect.
A failed initial check stops startup. `checkout` reports a rejected replacement
before SQLx retries it, keeping role drift distinct from pool saturation. The
rejection belongs to the acquisition that ran the connection hook. Raw SQLx
acquisition still rejects the backend but may retry until timeout.

SQLx 0.9.1 closes a connection when `after_connect` fails and backs off
before retrying. The pool future can still be pending after the rejection,
so its eventual error can hide the reason. The hook records the refusal in
`SESSION_REJECTION` scoped to that acquisition. Both `open_pool` and
`checkout` inspect the slot after each poll, including a pending poll.
Cancellation and the caller's deadline still take precedence at handoff.

A standby can lag behind a revocation, so every purpose
requires a primary. The migrator consumes its own `PgConnection` and stops on
session loss.

## Trust boundary

This version accepts **isolated loopback only**. SQLx 0.9.1 verifies TLS with
`VerifyFull` and the supplied PEM. Its AWS-LC feature also loads public WebPKI
roots. A [PostgreSQL 18 session](https://www.postgresql.org/docs/18/functions-info.html)
must report TLS and `scram-sha-256` for exactly the requested identity. SQLx
can answer a password challenge over TLS before that check runs. Remote use
requires exclusive configured roots and SCRAM enforcement before sending a
password. Keep native connection options and raw SQLx errors out of logs.

## Operation and cleanup

Pass one absolute Tokio deadline and a cancellation token through checkout,
access checks, transaction start and release. A zero timeout setting selects
the defaults below. Values are milliseconds.

| Operation | Connect or acquire | Lock | Statement | Idle in transaction |
| --- | ---: | ---: | ---: | ---: |
| Runtime | 500 | 75 | 250 | 2000 |
| `WriteTimeouts::begin` | Already checked out | 650 | 750 | Inherited |
| Migration | 500 | 25 | 5000 | Server setting |

The session check has a 250 ms budget. Call `check_access` with the required
operation and a bound SQLx boolean query for its current grants. The target
check and predicate run in one Repeatable Read transaction on the working
pool. The check rolls back before returning the session. A service owns its
schema checks, projection, permissions and response to failures after
readiness. Keep structural checks at startup.

`checkout` returns the native pooled connection. Cancellation or deadline
expiry at handoff discards the session and frees the slot. Borrow a checked-out
connection for one Read Committed write transaction. `WriteTimeouts::begin`
returns `AlreadyInTransaction` if SQLx already tracks a transaction on that
connection. Use SQLx transaction handles throughout, since raw SQL transaction
control bypasses this tracking. The caller retains the outer transaction and
owns commit, rollback and recovery of an unknown outcome.
Never race commit with request cancellation. Use
`release` for a reusable session. It waits for SQLx to finish handling the
connection, including any pending rollback. A successful return means this
finished within the caller's budget. SQLx may have closed the connection.
A cancelled return can discard the connection.
Discard an uncertain session explicitly. A release result cannot settle the
write. Drain users before calling `close` under a separate cleanup deadline.

## Verification

`just test-storage` runs the public integration tests
on a disposable PostgreSQL 18.7 container with generated credentials and TLS,
then restarts it as a standby and promotes it. The fixture changes grants and
authentication settings. Never point it at a shared database.
