# nilshift-rs

Your first commit should be a feature. Give product developers and coding agents an ordinary Rust foundation they own, with repeatable decisions made once at the right boundary.

**Think like a maintainer.** You are responsible for the code you write and the decisions you make. Exercise independent engineering judgment. Make choices as if you will be the one maintaining, debugging, and evolving this project for years to come.

## Go parity

- [Go nilshift](https://github.com/Dankosik/nilshift) is the canonical reference for platform architecture and functionality. Before a platform change, open the [roadmap](docs/roadmap.md) at the task, inspect the pinned Go decision, implementation, real caller, tests and relevant recovery guidance. Check the affected paths for later changes on Go main.
- Preserve ownership, component interactions and observable behavior. Choose idiomatic Rust types, crates and lifetimes. Apply [ADR 008](docs/decisions/008-go-parity.md) when evidence conflicts or a guarantee would change.
- Verify equivalent success, refusal and recovery scenarios. Report the Go revision compared, Rust evidence and remaining differences. An unread reference or missing capability stays open.

## Product rules

- Copy the platform once per product. Each executable selects its own dependencies, privileges and lifecycle. An unused capability must cost no platform code in that binary and require no server, migrations, secrets or configuration.
- Start at Layer 2 for the standard path. Compose independent Layer 1 components into thin runners and workflows. A service may use Layer 1 directly for one unusual operation. Layer 1 never imports Layer 2. Neither layer depends on examples, probes, tooling or product code.
- Prefer the standard library, mature crates and official SDKs in that order. Keep native Rust, Axum, Tower, SQLx and Tokio types at application boundaries. Avoid a private router, ORM, DI container, context, logger, runtime, macro language or project generator.
- Prefer the documented behavior of mature libraries as the default platform contract. Before introducing a stronger guarantee, identify a concrete failure, an external obligation or an existing caller that requires it. Existing implementation details and tests alone do not justify retaining a guarantee. When a library differs, reconsider the requirement before writing an adapter.
- Add a component when it removes repeated technical decisions or prevents a concrete failure. Put the decision in the product when changing it changes business meaning. Use modules until a distinct dependency, privilege or ownership boundary earns a separate crate.
- Treat probes as disposable evidence. Promote a proven behavior through its first service caller. Never depend on a probe from platform or service code.

## Contracts and failure

- Establish who can act, which facts commit together, and how the caller recovers a lost reply. Verify permissions before protected decoding and again before disclosing a saved result or conflict.
- Keep network effects outside database transactions. A timeout ends a wait. Only confirmation establishes success or rollback. Retain the original identity through recovery and keep unresolved obligations visible.
- Bound admission, waits, retries and drains. Track work that can outlive its caller. Avoid secrets and personal data in diagnostics. Test scarce privileges with real roles.
- Keep contracts near their owner. Generate only derived wire bindings. Protect already released clients, data and pending work in an adopting product. Independent copies choose their own evolution.

## Working here

- Read the vision, applicable decisions and owning callers. Use the Rust coding and testing skills and relevant specialist references when available. Write repository materials in English. Express invariants in names, types and falsifiable tests. Keep rationale in high-level documentation. Reserve handwritten source comments for required tool directives.
- Keep main read-only during development. Work on an isolated branch from the latest main. Give parallel writers separate worktrees. Preserve unrelated work. Publish and merge only with authorization.
- Run focused checks at the owning boundary and the repository checks for touched surfaces. Use real PostgreSQL and actual process boundaries for durability and recovery. Verify nonzero test execution. Keep measured evidence and limitations separate from design decisions. Never weaken a check to make it pass.
- Before calling a change ready, say what the next service reuses, what it must still implement and why. A smaller design or no change is valid when the evidence supports it.
