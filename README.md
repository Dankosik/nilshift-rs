# nilshift-rs

**Your first commit should be a feature.**

A Rust backend foundation for developers and coding agents. The goal is to copy the source once, pick the capabilities each process needs and start with a user action.

**Foundation** runs a stateless HTTP service. [Start your own service](docs/service.md) with one copy of the platform. The product owns its contract, settings, Axum routes and responses. The HTTP runner supplies startup, admission limits, health probes, diagnostics and bounded shutdown. Server TLS and OTLP export are optional.

For a process without an HTTP listener, use [typed settings and secrets](platform/bricks/config/README.md), [explicit trust roots](platform/bricks/tls/README.md) and [process lifetime management](platform/bricks/proc/README.md). The [PostgreSQL brick](platform/bricks/postgres/README.md) supports isolated loopback testing with verified TLS. A release job can pass its dedicated connection to the [migration brick](platform/bricks/migrate/README.md). Services own their SQL, role grants and postconditions.

Authentication, durable application writes and background jobs remain [Phase 0 experiments](probes/README.md). Keep probes out of product builds. The [roadmap](docs/architecture.md#delivery-sequence) places the first stateful release after Foundation.

[Vision](docs/vision.md) · [Architecture](docs/architecture.md) · [Decisions](docs/decisions/README.md)

## Try the example

From the repository root on Linux or macOS, use rustup with the pinned toolchain and a native C/C++ toolchain. Start [standalone](examples/standalone) on loopback.

```sh
cargo run --locked -p standalone -- --config examples/standalone/config/loopback.toml
```

In another terminal, try a [public calculation](examples/standalone/contracts/openapi.json). Expect `{"result":10}`. A lost reply is safe to retry because the calculation writes nothing. Stop the service with Ctrl-C.

```sh
curl -i -H 'Content-Type: application/json' -d '{"value":5}' http://127.0.0.1:8082/v1/double
```

The [integer decoder](examples/standalone/src/lib.rs) accepts `-0` and rejects decimal and exponent forms such as `-0.0` and `-0e0`. The usual serde_json number path treats `-0` as a float. Decoding through `i128` selects its integer scanner, then `i32::try_from` enforces the range in the contract.

## Verify the checkout

Run `just verify` for the full sequence used by the [pull request workflow](.github/workflows/verify.yml). Start with `just check` for a Docker-free edit cycle. Use Bash, just, jq, ShellCheck, Python 3.10+ with TLS 1.3, OpenSSL 3+, Make and CMake for AWS-LC, and the native linker, nm and strings. Cargo needs registry access for the first fetch. Only the last four commands below require a local Docker daemon with BuildKit and access to image and package registries.

| Command | Boundary |
| --- | --- |
| `just check` | Dependency boundaries (`just layers`), formatting, Clippy, workspace tests including the Phase 0 HTTP probe, shell checks |
| `just test-process` | Real HTTP and HTTPS processes, invalid startup, saturation, signals and drain deadlines |
| `just test-otlp` | Library tests with TLS and OTLP enabled, a local HTTPS collector, exported data, outages and bounded shutdown |
| `just artifacts` | Locked fetch, then offline native release builds and inspection of dependency trees, link maps, symbols and strings for three probes and three service profiles |
| `just test-storage` | Disposable PostgreSQL, verified sessions, pool cancellation, changed grants, standby refusal, migration lock loss and damaged history |
| `just test-integration` | Storage checks plus the Phase 0 competing writers, lost replies, worker death and recovery |
| `just test-image` | The database suite with an extra non-root producer write, then standalone images with loopback HTTP, TLS and TLS plus OTLP |
| `just test-adoption` | A renamed service and the service guide's Rust example in an isolated workspace with its own lockfile, offline tests, rejected settings and live requests |

`just test-process` and `just test-otlp` can run concurrently in the same checkout. They share Cargo's intermediate build cache. Each test run builds its executables in separate temporary target directories so a different feature selection cannot replace a running suite's binary.

`just verify` runs the database suite once through `test-image`. The suite deliberately denies grants, ends a migration session and kills a blocked worker it starts. No existing database, broker, identity provider or external collector is required.

Local verification covers Apple Silicon macOS and Linux ARM64 containers. Hosted runner results are separate. Check the actual workflow run for the revision you intend to use.

## Ownership

The [Go implementation](https://github.com/Dankosik/nilshift) and Rust implementation share product principles and observable recovery scenarios. Each has its own source, dependencies, release cadence and verification.

[MIT license](LICENSE) · [Contributor guidance](AGENTS.md)
