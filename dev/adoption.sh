#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."

version=$(sed -n 's/^channel = "\(.*\)"$/\1/p' rust-toolchain.toml)
volume=$(docker volume create)
trap 'docker volume rm "$volume" >/dev/null' EXIT
product() {
    local network=$1
    shift
    docker run --rm -i --network "$network" --volume "$volume:/copy" --workdir /copy/product \
        --env CARGO_HOME=/copy/registry --env RUSTUP_TOOLCHAIN="$version" \
        "rust:$version-slim-trixie" "$@"
}

git ls-files -z Cargo.toml LICENSE rust-toolchain.toml platform examples/standalone |
    tar -cf - --null -T - |
    product bridge bash -euc '
        tar -xf -
        mv examples services
        mv services/standalone services/calculator
        sed -i -e "s|^members = .*|members = [\"platform/bricks/*\", \"platform/assembly/*\", \"services/*\"]|" \
               -e "/^sqlx = /d" -e "/^riverqueue = /d" Cargo.toml
        cd services/calculator
        sed -i s/standalone/calculator/g Cargo.toml src/main.rs tests/double.rs
        cd ../..
        cargo generate-lockfile
        cargo fetch --locked
    '

product none cargo metadata --format-version 1 --all-features --frozen </dev/null |
    jq -er '
        [.packages[] | select(.source == null) | .manifest_path] as $paths |
        if .workspace_root == "/copy/product" and .target_directory == "/copy/product/target"
           and ($paths | index("/copy/product/services/calculator/Cargo.toml"))
           and all($paths[]; startswith("/copy/product/platform/") or
                             . == "/copy/product/services/calculator/Cargo.toml")
        then .target_directory, $paths[]
        else error("unexpected workspace, target, or local dependency: \($paths)") end'

product none bash -seu -o pipefail -- "$PWD" <<'CHECK'
manifest=services/calculator/Cargo.toml
cp "$manifest" original
printf '\n[build-dependencies]\nconfig = { path = "%s/platform/bricks/config" }\n' "$1" >>"$manifest"
if cargo metadata --format-version 1 --frozen > /dev/null 2>error; then
    echo "Unexpected access to the original workspace" >&2
    exit 1
fi
grep -F "$1/platform/bricks/config/Cargo.toml" error || { cat error >&2; exit 1; }
mv original "$manifest"

cargo build --frozen -p calculator
cargo test --frozen -p calculator --test double | tee results
grep -Eq '^test result: ok\. [1-9][0-9]* passed' results
CHECK

product none timeout 15 bash -seu <<'CHECK'
target/debug/calculator --config services/calculator/config/loopback.toml &
server=$!
until { exec 3<>/dev/tcp/127.0.0.1/8082; } 2>/dev/null; do
    kill -0 "$server"
    sleep 0.05
done
body='{"value":5}'
printf 'POST /v1/double HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: %d\r\n\r\n%s' "${#body}" "$body" >&3
response=$(cat <&3)
echo "$response"
[[ "$response" == 'HTTP/1.1 200 '*$'\r\n\r\n''{"result":10}' ]]
kill -TERM "$server"
wait "$server"
CHECK
