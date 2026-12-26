# nilshift-rs

**Your first commit should be a feature.**

A Rust backend foundation for developers and coding agents. The goal is to copy the source once, pick the capabilities each process needs and start with a user action.

**Phase 0** explores the risky boundaries before the first platform API. This checkout contains runnable experiments and architectural decisions. The reusable platform and example services are still ahead. Keep the probes out of product builds.

[Vision](docs/vision.md) · [Architecture](docs/architecture.md) · [Decisions](docs/decisions/README.md) · [Evidence and limitations](probes/README.md)

## Start with a user action

A team admin invites a colleague. The product decides who can invite, which changes matter on a retry and when sending another email is allowed. The platform should handle authenticated HTTP, a single local commit, a durable handoff and recovery from a missing response.

Once a caller can safely repeat that action, try a harder change. Add an explicit request for another email. The service should only have to change its contract, permission rule, quota and delivery identity. It should keep the existing lifecycle, transaction and worker machinery.

## Run the experiments

Use rustup with the pinned toolchain, a native compiler and build tools for AWS-LC, Bash, just, jq and ShellCheck. The database suites use Docker with a disposable loopback PostgreSQL instance and OpenSSL for ephemeral passwords. Artifact inspection uses the native linker, nm and strings on macOS or Linux.

| Command | Boundary |
| --- | --- |
| `just check` | Formatting, Clippy, Docker-free tests including a loopback HTTP server, shell checks |
| `just test-integration` | Database roles, migrations, competing writers, lost replies, worker death and recovery |
| `just artifacts` | Independently built release executables, link maps, symbols and embedded SQL |
| `just test-image` | Build the non-root producer image and run the database suite with an extra container write |

The integration suite deliberately denies grants, ends a migration session and kills a blocked worker it starts. It operates on a database it creates. No existing database, identity provider, broker or email account is required.

## Ownership

The [Go implementation](https://github.com/Dankosik/nilshift) and Rust implementation share product principles and observable recovery scenarios. Each has its own source, dependencies, release cadence and verification.

[MIT license](LICENSE) · [Contributor guidance](AGENTS.md)
