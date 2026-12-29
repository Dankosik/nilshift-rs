# Start a stateless HTTP service

Start with the user's action and its retry rule. For example, an editor previews a scaled value. A lost reply is safe to retry because the calculation writes nothing. Save the contract in `services/preview/contracts/openapi.json` before wiring the route. Specify public access (`security: []`), `POST /v1/scale`, a closed JSON object with one required signed 32-bit integer `value`, and a 64-bit `result`. With a scale of 3, `{"value":5}` returns 200 and `{"result":15}`. Document errors and test the mounted operation against those examples.

## Copy once per product

In an empty directory take the following from one revision. Skip this step if you already have the product workspace.

- Copy all of `platform/`, including its tests, and `docs/service.md`. Retain the copyright and permission notice in `LICENSE` with copies and distributions. Check third-party notices for the dependencies you ship.
- Copy `rust-toolchain.toml`, `dev/Dockerfile` and `.dockerignore`. For native builds use rustup on Linux or macOS with a C/C++ toolchain, Make and CMake for AWS-LC.
- Start the root `Cargo.toml` from the same revision. Keep resolver 3, workspace package defaults, dependency versions, feature settings and lints. Remove the probe-only `riverqueue` declaration. Keep `sqlx` for the storage bricks. A stateless service omits those bricks from its own dependencies. Keep `openapiv3` only if your contract tests use it. Replace `members` with `["platform/bricks/*", "platform/assembly/*"]`. Add `"services/*"` when the first package exists.

Leave upstream history, examples, probes, verification tools, test packages, Cargo.lock and build outputs behind. The product owns one lockfile and the evolution of its copy.

## Define the package

Create `services/preview/Cargo.toml`. Each executable enables its own optional capabilities.

```toml
[package]
name = "preview"
version = "0.1.0"
edition.workspace = true
publish.workspace = true

[lints]
workspace = true

[features]
tls = ["http-api/tls"]
otlp = ["http-api/otlp"]

[dependencies]
axum.workspace = true
http-api = { path = "../../platform/assembly/http-api" }
serde.workspace = true
web = { path = "../../platform/bricks/web" }
```

In `services/preview/src/main.rs`, give the Layer 2 runner a stable name and a function returning an ordinary Axum router. The product type validates its required settings before bind. Use `http_api::run("preview", router)` with a zero-argument router and omit `[product]` when no product settings are needed.

Call `http_api::run` or `http_api::run_with_product` once from a synchronous `main`. The runner replaces the process-wide panic hook, installs the global tracing subscriber and starts its own Tokio runtime. Leave the global subscriber unset before startup. Calling the runner from an async context can panic.

```rust
use std::{num::NonZeroU16, process::ExitCode};

use axum::{Router, extract::State, routing::post};
use serde::{Deserialize, Serialize};
use web::{JsonObject, JsonResponse};

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct Settings {
    scale: NonZeroU16,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Input {
    value: i32,
}

#[derive(Serialize)]
struct Preview {
    result: i64,
}

async fn scale(
    State(settings): State<Settings>,
    JsonObject(input): JsonObject<Input>,
) -> JsonResponse<Preview> {
    JsonResponse(Preview {
        result: i64::from(input.value) * i64::from(settings.scale.get()),
    })
}

fn router(settings: Settings) -> Router {
    Router::new()
        .route("/v1/scale", post(scale))
        .with_state(settings)
}

fn main() -> ExitCode {
    http_api::run_with_product("preview", router)
}
```

The [web brick](../platform/bricks/web/README.md) provides bounded JSON extraction and problem responses. The default `serde_json` decoder for `i32` rejects `-0`. If your contract accepts the integer token `-0` and rejects decimal and exponent forms such as `-0.0` and `-0e0`, use a field deserializer that reads an `i128` and narrows it with `i32::try_from`.

For one operation with a domain refusal, return `Result<JsonResponse<Preview>, web::Problem>` and choose `Problem::Custom { status, code }` with a fixed public code. For a different wire format, replace just that route's extractor. The runner sets [the default body limit](../platform/bricks/web/README.md#request-body-limits) for Axum extractors such as `Bytes`. If you read a raw `Body`, enforce the injected `web::BodyLimit` while reading. The runner owns admission, diagnostics, transport, signals and shutdown. It provides no user authentication or durable effects.

## Run from the product root

Use these local values in `services/preview/config/local.toml`. Pick operating limits from your workload. Allow at least the request and write budgets together for drain.

The configuration, TLS certificate chain, TLS private key and OTLP CA certificate must be regular files. Startup opens each file in nonblocking mode before checking its type, so it can reject a named pipe without waiting for a writer.

The TOML file passed to `--config` may contain up to 65,536 bytes (64 KiB), including whitespace. For larger files, startup reports `class=too_large` and `field=file`.

Startup decodes the TOML document structure first and then each settings table. This lets diagnostics identify the document or a specific section without exposing parser messages or input values.

Startup reports `class=invalid_config` and `field=server` if `max_in_flight` exceeds `tokio::sync::Semaphore::MAX_PERMITS`, even when the value decodes successfully.

```toml
[server]
listen = "127.0.0.1:8082"
max_connections = 128
max_in_flight = 32
max_body_bytes = 4096
header_timeout_ms = 1000
request_timeout_ms = 1000
write_timeout_ms = 500
idle_timeout_ms = 30000

[transport]
mode = "loopback"

[shutdown]
withdraw_ms = 250
drain_ms = 2250
cleanup_ms = 1000

[product]
scale = 3
```

Run `cargo generate-lockfile` once for a new workspace. Review and commit the product's `Cargo.lock`. Build each executable separately. Run the client from a second terminal.

```sh
cargo run --locked -p preview -- --config services/preview/config/local.toml
curl --json '{"value":5}' http://127.0.0.1:8082/v1/scale
```

Check `GET /livez` and `GET /readyz` for 200. Neither path belongs in your router. SIGINT or SIGTERM closes admission and withdraws readiness before draining. Check the exit status. Test invalid input and a startup failure such as `scale = 0` too.

## Ship with TLS

Plain HTTP requires a loopback IP. For HTTPS use `--features tls`, set `server.listen` to an appropriate IP and port (for example `"0.0.0.0:8443"` inside the container) and replace the transport table.

```toml
[transport]
mode = "tls"
certificate_file = "/run/nilshift/server.pem"
private_key_file = "/run/nilshift/key.pem"
handshake_timeout_ms = 1000
```

Build from the product root with `docker build -f dev/Dockerfile --build-arg PACKAGE=preview --build-arg FEATURES=tls -t preview:local .`. Keep package and binary names identical. Mount the [PEM files](../platform/bricks/tls/README.md) and config read-only, readable by UID 65532, and pass `--config /run/nilshift/service.toml` to the image. Verify the server name and chain from the client. The build context admits manifests and Rust sources under `src/`. Review `.dockerignore` if a new build needs additional files.

Local diagnostics need no collector. To export, build with `FEATURES=tls,otlp` and add [the OTLP table and separate CA](../platform/bricks/telemetry/README.md). Requesting a feature absent from the binary fails startup.
