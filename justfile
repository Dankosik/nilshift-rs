default:
    @just --list

verify: check test-process test-otlp artifacts test-image test-adoption

layers:
    python3 dev/layers.py

check: layers
    cargo fmt --all -- --check
    CARGO_BUILD_WARNINGS=deny cargo clippy --locked --workspace --all-targets --all-features
    cargo test --locked --workspace
    shellcheck dev/*.sh

test-process:
    python3 -B -X dev tests/process/test_process.py

test-otlp:
    cargo test --locked -p http-api -p web -p telemetry --all-features --lib
    python3 -B tests/process/otlp.py

test-storage:
    bash dev/storage.sh

test-integration: test-storage
    bash dev/postgres.sh

test-image: test-storage
    docker build -f dev/Dockerfile -t nilshift-rs:phase0-producer .
    bash dev/postgres.sh --image
    python3 -B tests/process/test_image.py

test-adoption:
    bash dev/adoption.sh

artifacts:
    cargo fetch --locked
    CARGO_NET_OFFLINE=true bash dev/artifacts.sh
