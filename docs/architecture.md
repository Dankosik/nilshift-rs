# Target architecture

The boundary is the promise after a successful operation. Start with the smallest set of processes that can keep it. The [phase-zero record](../probes/README.md) separates experiments from implemented platform capabilities.

## Structure of the eventual template

```text
platform/
  bricks/       independent capabilities
  assembly/     process runners and multi-component workflows
  sql/          reusable schemas, grants and postconditions
examples/       verification services
tests/          cross-process, contract and independent-copy checks
build/          parameterized release builds
deploy/         operating profiles and diagnostics
docs/           decisions, service guide and recovery guidance
```

In a product, keep one platform next to the services. A simple stateless API can be one package. Give an API, worker and one-shot migrator separate packages when they require different dependencies and permissions. Keep contracts, append-only migrations, current permission rules and the decision about equivalent requests with the service that owns the data.

## Source relationships

```mermaid
flowchart TB
    Service[Product operation] --> Assembly[Layer 2 · Runner or workflow]
    Service -->|Special semantics| Bricks[Layer 1 · Independent capabilities]
    Assembly --> Bricks
    Bricks --> Native[Standard Rust and specialist libraries]
    Service --> Native
```

The layers run inside each executable. An HTTP runner owns admission, readiness, shutdown and cleanup. A protected-route assembly connects issuer trust and route policy. A database-backed API adds a pool. A command workflow elects one writer and recovers saved responses. Each can change independently. A reservation with its own durable business key can bypass that workflow while retaining the HTTP assembly.

The expected interfaces are ordinary Axum handlers and routers, Tower middleware, borrowed SQLx transactions, explicit time budgets, standard clients and typed Rust results. A capability should be usable without importing the rest of the platform. Keep test identities, failure harnesses and tools outside that graph.

## A local write

```mermaid
flowchart LR
    Client --> API
    API -->|One commit| DB[(PostgreSQL)]
    DB -->|Durable job| Worker
    Worker -->|Outside SQL| Provider
    Worker -->|Evidence| DB
```

The API checks the actor and action before decoding protected input. The product rechecks mutable permissions in the winning transaction. One commit records the change, evidence for replay and any required follow-up. The API can now report the accepted change. A worker checks whether the effect is still authorized, calls the provider outside the transaction and persists the outcome.

| Intent | Identity and next action |
| --- | --- |
| Recover a lost creation response | Same caller, scope, key and intent. Reauthorize disclosure. Return the original result without another job |
| Repair an interrupted delivery | Same delivery reference and provider key. Reconcile ambiguous acceptance before attempting the effect again |
| Ask for a new email | New operation and key. Check permission and quota for the original invitation. Commit a distinct delivery |
| Read current state | Read the resource under current permissions. A historical receipt can describe an earlier state |

## Independent owners

Only a separate owner earns a second service. Its database, releases and recovery procedures are independent. Use authenticated unary RPC for a result required now. Exchange identity explicitly for the target audience when acting on behalf of a user.

For an independent reaction, the writer stores an immutable publication job with the winning write. Only the relay needs publish credentials. It waits for the broker acknowledgement. A subscriber commits its inbox identity, local change and mandatory next job together before acknowledgement. Preserve conflicts for inspection. Consumers own ordering rules and gaps. No cross-store atomicity or automatic convergence after independent restores is implied.

## Delivery sequence

1. **Phase 0** tests protected operations, transactional jobs, cancellation, process boundaries and recovery.
2. **Foundation** delivers a runnable stateless service with configuration, transport, telemetry and graceful shutdown. Verify an independent copy without the upstream checkout.
3. **Stateful service** adds invitations, migrations, authorization, idempotency, local jobs, a real provider adapter and a second product brief. This is the first proposed release boundary.
4. **Independent services** add delegated RPC and durable messaging with repair paths.
5. **Commercial workflows** test conflicting reservations, payment uncertainty and reconciliation.

[Decision register](decisions/README.md)
