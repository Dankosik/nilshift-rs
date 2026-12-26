# ADR 003 · Contract-first HTTP and explicit identity

**Accepted.** A service owns its external OpenAPI document. Clients and any generated bindings derive from it. Keep native Axum handlers and Tower composition. Use Protobuf for unary RPC and versioned events when a second owner needs them.

## Binding and request order

A protected operation needs an unambiguous method, path, operation identity and explicit authentication policy. Reject unsupported or missing bindings and scope drift at assembly. A profile-specific operation belongs only to clients of that profile. A server generator is optional when it would take control of decoding, access checks or response ownership.

Represent scopes on the actual OpenID Connect or OAuth scheme. [OpenAPI 3.0 security requirements](https://spec.openapis.org/oas/v3.0.3.html#security-requirement-object) require an empty array on plain HTTP bearer. Keep trusted issuers and verification keys in server configuration. API access tokens, browser login tokens and workload credentials have distinct audiences and purposes.

Apply admission and transport limits, verify credentials and action scopes, then bind parameters and read bounded input. The product checks current resource permission, including before replay or disclosure of a conflict. Standardize application and framework rejections as [problem details](https://www.rfc-editor.org/rfc/rfc9457.html). Preserve challenge and method headers. Keep one response owner.

## Consequences

The application still owns intent and authorization. A schema diff alone cannot catch a reordered middleware chain or a retry that leaks a saved result. Exercise the mounted service with allowed and denied clients, malformed input and a sender that withholds its body. Reconsider generation when a standard tool preserves those boundaries with less local work.

[Decision register](README.md)
