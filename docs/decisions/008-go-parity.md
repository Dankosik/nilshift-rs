# ADR 008 · Architecture and functional parity with Go

**Accepted.** [Go nilshift](https://github.com/Dankosik/nilshift) is the
canonical design and functional reference for nilshift-rs. A port inherits
the decisions already made by the Go project. Reopening them per language
would let services with the same responsibilities make incompatible
promises about trust, recovery and operations.

## What must carry over

| Boundary | Invariant | Rust design freedom |
| --- | --- | --- |
| System | Same owners, process roles, privileges, dependency direction, optional profiles and interactions between components | Module and crate layout, Cargo features, native library selection |
| Caller | Same capabilities, wire semantics, validation order, permission checks, results, errors and safe next actions | Axum extractors, Tower composition, functions, enums, traits and borrowing |
| Durability | Same transaction boundaries, identities, contention rules, handoff, retry authority and recovery windows | Native SQLx transactions, explicit lifetimes, scoped tasks and cancellation |
| Operations | Same startup checks, budgets, admission, drain order, diagnostic meaning, maintenance, rollout and repair paths | Tokio scheduling, Rust runtime signals, configuration syntax and build tools |

A different library must support the required interactions. A queue
that needs a separate commit changes the system design. A transaction
borrowed by the enqueue operation preserves it. Keep the queue decision
conditional under [ADR 006](006-delivery.md). A library limitation leaves
a gap until a viable implementation or an explicit design change resolves it.

## Which evidence decides

Use the [roadmap baseline](../roadmap.md#go-reference) for reproducible
comparisons. Read the Go ADR and owner documentation, then trace a real
caller through the implementation and its tests. Include stored SQL,
wire contracts, profiles and operator instructions where relevant.
When main advances, compare the affected paths, callers and checks. Carry
forward relevant fixes explicitly and cite the revision actually used.
Update affected references together when advancing the baseline. A moving
branch alone cannot establish what a completed port implements.

The Go decision describes intent. Code and tests establish which cases
the reference actually handles. If they disagree, identify the smallest
observable difference and its consequence. Preserve existing Rust safety
and compatibility obligations. Report a suspected Go defect with evidence
and test the intended behavior. Never reproduce a known defect for parity.
A change to ownership, guarantees or available functionality needs an
explicit decision from the project owner and a recorded ADR change before
claiming equivalence. Continue work on unaffected behavior. Ordinary
implementation choices need no exception process.

## Evidence for completion

Compare the same inputs and failure points at the public boundary. Check
the reply, durable state, subsequent caller and operator recovery. Exercise
both the permitted and refused paths. Include Rust-specific failures such
as a dropped future while a commit is in flight. Separate tests actually
run from source inspection, controlled fixtures and unverified live effects.
Identify the Go revision, Rust checks and any remaining gap in the change
summary. An unimplemented optional profile is still pending parity even
when every current binary can omit it.

The projects own separate releases and lockfiles. The reference is a
design input only. Building and operating an adopted Rust copy requires
no Go checkout or Go runtime. Preserve shared protocol contracts where
specified. A shared database, a rolling Go-to-Rust binary replacement or
interchangeable private encodings require their own compatibility evidence.

[Decision register](README.md) · [Vision](../vision.md)
