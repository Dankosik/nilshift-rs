# Your first commit should be a feature

A team should be able to give a developer or coding agent a product brief tonight and review a credible backend for frontend integration in the morning. The brief describes users, permissions, data and outcomes. Most of the work should be about those decisions.

## One architecture in Go and Rust

We aim for architectural and functional parity with
[Go nilshift](https://github.com/Dankosik/nilshift). A team choosing Rust
should inherit the same decisions about which process owns a resource,
what commits together, how components cooperate and what an operator can
recover. A caller who loses a reply should have the same safe next action
in either language.

Developers should still recognize ordinary Rust. Ownership can prevent a
second use of a transaction. An enum can distinguish rollback from a lost
acknowledgement. The [parity decision](decisions/008-go-parity.md) defines
what must carry over. The [roadmap](roadmap.md) identifies the Go evidence
and the checks still owed for each capability.

## A useful division of work

| The foundation should settle once | Each product owns |
| --- | --- |
| Serve requests, limit work, verify identity and drain processes | Which action each user may perform on a resource |
| Own connections and distinguish failed writes from uncertain outcomes | What constitutes the same intent and which result may be disclosed now |
| Commit local work with the change and recover interrupted attempts | What the system owes after success and when an obligation can expire |
| Provide provider adapters, authenticated RPC and recoverable event delivery | Recipients, pricing, cancellation, compensation and evidence of completion |
| Supply safe diagnostics, build inputs, health signals and recovery guidance | Release compatibility, operating limits, retention and on-call responsibility |

## A product owns the source

One product may run a single API. Another may have several independent services, workers and release jobs. Both start with one editable copy of the platform. Selection happens per executable. A service that has no persistent state must start without a database, queue, cache or their credentials.

An independent copy can adapt upstream fixes together with their regression tests. Its own clients, stored data, pending jobs and recovery windows determine how long it must keep old formats readable.

## The overnight test

Give a fresh checkout, the service guide and a different product brief to someone who has never seen the verification examples. Ask them to deliver one useful action and show what happens when the reply is lost. Inspect the result.

If the author had to invent a queue lease, rebuild shutdown, duplicate middleware order or learn a private query language, the platform has missed its goal. If they had to decide whose permission matters, which request counts as a duplicate or when to contact a customer, the boundary did its job.

Keep a capability when removing it would repeat engineering work or reopen a real failure. Prefer standard Rust and well-maintained libraries. Challenge any local rule that requires a framework-sized workaround before implementing it.

[Architecture](architecture.md) · [Decisions](decisions/README.md)
