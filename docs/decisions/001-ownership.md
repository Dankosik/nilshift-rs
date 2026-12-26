# ADR 001 · Product-owned source and two layers

**Accepted.** Distribute a complete, editable platform once per product. Keep operational templates for the capabilities the product uses. A product builds and runs without the upstream checkout, a central SDK, a component installer or coordinated upgrades.

## Responsibility

Start with the standard library, then a maintained specialist crate or official SDK. Put safe defaults for one technical capability in an independent Layer 1 component. Put repeatable ordering and failure handling across components in a thin Layer 2 assembly. Keep business-specific choices in the service.

Use familiar Rust and ecosystem types at application boundaries. Keep a direct path to individual components for any operation with different semantics. A registration language, private runtime, router, logger, ORM or dependency container would force every adopter to learn and maintain another framework.

## Consequences

The product owns its copy and any fixes it imports. A shared fix inside one product requires retesting its affected callers. Independent products own compatibility with deployed clients and persisted obligations. Revisit a proposed abstraction whenever removing it would leave all existing callers just as safe and simple.

[Decision register](README.md)
