# Phase 0 · Evidence and limits

**Decision.** Proceed to a stateless foundation. Axum, a contract-first HTTP boundary, SQLx and supervised Tokio writes are viable for the exercised paths. Keep River as the first local-queue candidate, conditional on the permissions and distribution constraints below. No reusable application API is frozen.

These are isolated experiments. The HTTP probe validates a request without persisting it. The database probe uses a synthetic single-owner command key and a database confirmation in place of external mail. They do not form an end-to-end invitations service.

## Reproduce the evidence

Run from the [workspace root](../README.md). Use a local Docker daemon. Each database run creates a dedicated container on a random loopback port and removes it on exit. The credentials are generated for that run. Never point a probe at a product database. The harness deliberately ends a session, revokes grants, drops a fixture constraint and sends SIGKILL to one of its own workers.

| Command | Evidence to look for |
| --- | --- |
| `just check` | Five mounted HTTP and socket checks, formatting, Clippy and shell validation. The database suite is separate |
| `just test-integration` | One competing-migration test, seven recovery tests and explicit database assertions at the process boundary |
| `just artifacts` | Three separate release builds. The native output directory retains the dependency trees, link maps, symbols and printable strings |
| `just test-image` | A fresh producer image and the database suite with an extra command executed inside that image |

The worker death message is intentional. A successful run must continue through successor leadership, recovery, cleanup and the final schema check. Do not infer success from a zero-test target.

## Recorded run

On 26 December 2026 the host was Apple Silicon macOS. The locked workspace used Rust 1.100.0, Axum 0.8.9, Tokio 1.55.0, SQLx 0.9.1 and River 0.6.0. The database was PostgreSQL 18.7 in Docker. The non-root Linux image ran on ARM64. Repeat the checks when changing the stack.

### Can ordinary handlers follow the contract?

The OpenAPI document uses JSON, a standard serialization that avoids a YAML parser in the serving probe. The binding selects a single explicit POST operation. It rejects a missing operation identity, a different scope set, an anonymous alternative or an additional path. Redocly accepted the document. The application still owns the request type and a small policy check.

An ephemeral Ed25519 issuer supplied signed tokens. A live HTTP client sent only headers and withheld the promised body. The server returned a Bearer challenge without waiting for the upload. The mounted router distinguished invalid tokens, insufficient scope and invalid input. It rejected a wrong audience, issuer, signature or token class, expired credentials, malformed JSON, unknown or duplicate fields, non-object input and oversized payloads. Application errors were rendered as problem details.

**Limit.** This only qualifies one route and a pinned verification key. Discovery, JWKS caching and rotation, browser sessions, live TLS, client generation, complete schema parity and resource authorization remain service-level work. Do not reuse the probe as a general OpenAPI interpreter.

### What survives a failure?

| Disturbance | Observed result |
| --- | --- |
| Withhold the job sequence privilege or the update privilege on job kind | PostgreSQL denies enqueue. Neither the command nor its job survives |
| Race two requests while the first commit is blocked | The second waits on the first transaction. Both callers get the same ID. Only one job exists |
| Reuse a key with different intent | The producer rejects the mismatch and preserves the original rows |
| Reject a deferred foreign key at commit | The caller sees a definite rollback. No command or new job survives |
| Drop the caller while PostgreSQL is processing COMMIT | Drain remains pending until the database can finish. One obligation survives |
| Suppress the database response after COMMIT reaches the server | A separate connection sees the durable row and job before the transport is cut. The caller sees an unknown outcome. Replaying the key returns the original ID |
| Lose both the caller and the commit acknowledgement | Supervision receives an unresolved outcome. The same key reconciles the result |
| Interrupt BEGIN after PostgreSQL reports an open transaction | Both the supervised path and a direct SQLx cancellation control returned the same backend session idle and outside any transaction on the next checkout |

The transport fixture forwards opaque loopback bytes. A deferred database trigger and an advisory lock let the test stop progress at commit. A second session observes server state. No driver acknowledgement is fabricated. The BEGIN fixture first waits for the pool to finish returning the previous connection, so it blocks the intended exchange.

The [River transaction guidance](https://docs.rs/riverqueue/0.6.0/riverqueue/#inserting-jobs) warns about cancelling a raw begin. That failure did not reproduce on the locked SQLx patch in this setup. Keep the regression test and keep the PostgreSQL component independent of the queue. This observation does not establish safety for all drivers, versions or interruption points.

### Can one migration plan retain authority?

With only a one-connection limit, the original pool reconnected after session termination and executed the next DDL. The corrected plan rejects replacement connections. The first runner upgrades the queue, a second waits for its session lock and the observer terminates the first backend. The old runner fails before applying service DDL. The successor applies the service migration. The old runner still cannot resume after the successor releases its lock.

A second counterexample exposed a different failure. Removing the request primary key initially passed a no-op verification and two submissions created two jobs. The migrator now checks the unique key and required grants on reruns. The write targets the key explicitly, so a missing constraint also prevents an unchecked writer from inserting. The harness verifies drift on the producer and worker roles.

**Limit.** This covers one session-affine PostgreSQL topology. A transaction pooler, independent restores and live rolling upgrades need separate evidence.

### What happens when the worker dies?

The worker is killed after claiming the job while its confirmation insert is blocked by a real database lock. The old attempt leaves no confirmation. A new leader rescues the job, finishes on attempt two and records a single confirmation. The confirmation and completed queue row have the same PostgreSQL transaction identity. A separate check verifies the producer command and original job share their transaction identity.

Both leaders ran cleanup with backdated terminal rows. Completed rows disappeared while cancelled and exhausted rows remained. The successor accepted termination and exited successfully. The profile disabled queue reindexing under the worker role.

**Limit.** This is single-kind recovery with successive leaders. Mixed-version leaders, uncertain external acceptance, retry windows and independent consumer recovery are still open. Keep a complete kind registry on every eligible leader. A PostgreSQL confirmation does not guarantee exactly-once mail.

## Binary and permission decisions

The producer, worker and migrator were built in different Cargo invocations. All three graphs contain the River migration package. In native release link maps, excluding discarded symbols, schema-name helpers appeared in all three. The PostgreSQL migration runner and embedded schema markers appeared only in the migrator. Rescue markers appeared only in the worker. Runtime roles lacked schema creation and migration ledger rights. This is target-specific evidence, not proof of zero bytes from every transitive crate.

The producer requires SELECT on the job table and column-specific UPDATE on job kind for the [River insert statement](https://github.com/riverqueue/river/blob/03b193e2a263b52ac523de36eafa45375c1b99b6/rust/riverqueue/src/client/insert.rs#L865-L875). A grant on that column also permits changing existing job kinds. Use this profile only inside one service trust boundary where that authority is acceptable. A product requiring strict insert-only access needs a different qualified insertion path before adoption.

The container build fetched locked dependencies, compiled without network access and ran the producer on glibc in a distroless image as UID 65532. An external query confirmed its command and job. The Rustls dependency graph selected AWS-LC. The database fixture used plaintext loopback. A verified TLS handshake, the worker and migrator images, other CPU architectures and a release supply chain remain unverified.

## Distribution boundary

The project uses the [MIT license](../LICENSE). The locked River client, macros and migration package declare MPL-2.0. Keep upstream notices and the exact corresponding source available for any covered portions distributed in executable form. Review the intended distribution and modifications against the [MPL text](https://www.mozilla.org/en-US/MPL/2.0/#responsibilities) and [Mozilla FAQ](https://www.mozilla.org/en-US/MPL/2.0/FAQ/) before shipping. This experiment supplies neither legal clearance nor a release notice bundle.

[Architecture decisions](../docs/decisions/README.md) · [Target architecture](../docs/architecture.md)
