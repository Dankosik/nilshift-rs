# ADR 002 · Workspace and release boundaries

**Accepted.** Use one virtual Cargo workspace per product, one tracked lockfile, workspace dependency versions and local unpublished packages. A distinct release target, privilege boundary or dependency graph earns a package. Use modules for smaller divisions of responsibility.

## Build each process independently

Do not rely on a workspace build to prove dependency isolation. [Cargo can unify features across selected packages](https://doc.rust-lang.org/cargo/reference/resolver.html#features). Build each shipping package in its own invocation. Keep dev tooling, verification services and fault injection outside reusable platform dependencies.

Check three different facts. A resolved graph shows compile dependencies. A release artifact shows retained code and data. A process started with only its own credentials shows its actual operating needs. A package name in a lockfile settles none of the last two questions.

## Consequences

A stateless executable must be usable without SQL, jobs or broker infrastructure. A producer may need queue insertion primitives. It must not contain a runnable schema upgrader, operate worker maintenance or need a broker credential. Shared library utilities may remain reachable. If a library bundles a forbidden runtime path, split the dependency or replace it.

Check adoption by moving a complete copy into a clean product directory. Rebuild derived bindings from product contracts. Remove upstream test fixtures and verify every selected executable independently.

[Decision register](README.md)
