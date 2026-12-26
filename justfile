default:
    @just --list

check:
    cargo fmt --all -- --check
    cargo clippy --locked --workspace --all-targets --all-features -- -D warnings
    cargo test --locked --workspace
    shellcheck dev/*.sh

test-integration:
    bash dev/postgres.sh

test-image:
    docker build -f dev/Dockerfile -t nilshift-rs:phase0-producer .
    bash dev/postgres.sh --image

artifacts:
    bash dev/artifacts.sh
