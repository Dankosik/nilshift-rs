#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."

toolchain=$(docker build -q --target toolchain -f dev/Dockerfile .)
volume=$(docker volume create)
trap 'docker volume rm "$volume" >/dev/null' EXIT
product() {
    local network=$1
    shift
    docker run --rm -i --network "$network" --volume "$volume:/copy" --workdir /copy/product \
        --env CARGO_HOME=/copy/registry "$toolchain" "$@"
}

git ls-files -z Cargo.toml LICENSE rust-toolchain.toml platform examples/standalone |
    tar -cf - --null -T - |
    product bridge bash -euc '
        tar -xf -
        mv examples services
        mv services/standalone services/calculator
        sed -i -e "s|^members = .*|members = [\"platform/bricks/*\", \"platform/assembly/*\", \"services/*\"]|" \
               -e "/^riverqueue = /d" Cargo.toml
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

awk '/^```rust$/ { source = 1; next } /^```$/ && source { exit } source' docs/service.md |
    product none bash -euc 'mkdir -p services/calculator/src/bin && cat >services/calculator/src/bin/preview.rs'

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

cargo tree --frozen -p calculator -e normal > dependencies
if grep -E ' (postgres|migrate|sqlx|riverqueue) v' dependencies; then
    echo "Unexpected storage dependency in the stateless service" >&2
    exit 1
fi
cargo build --frozen -p calculator --bins
cargo test --frozen -p calculator --test double | tee results
grep -Eq '^test result: ok\. [1-9][0-9]* passed' results
CHECK

check_responses() {
    jq -es '
        length == 4 and .[0] == {"result":10} and .[3] == {"result":15}
        and (.[1:3] | all(.fields.event == "startup_failed" and
                          .fields.class == "invalid_config" and .fields.field == "product"))'
}

product none timeout 15 bash -seu <<'CHECK' | check_responses
run_action() {
    local binary=$1 config=$2 path=$3 server response body='{"value":5}'
    "target/debug/$binary" --config "$config" &
    server=$!
    until { exec 3<>/dev/tcp/127.0.0.1/8082; } 2>/dev/null; do
        kill -0 "$server"
        sleep 0.05
    done
    printf 'POST %s HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: %d\r\n\r\n%s' "$path" "${#body}" "$body" >&3
    response=$(cat <&3)
    exec 3>&-
    [[ "$response" == 'HTTP/1.1 200 '*$'\r\n\r\n'* ]]
    printf '%s\n' "${response#*$'\r\n\r\n'}"
    kill -TERM "$server"
    wait "$server"
}

plain=services/calculator/config/loopback.toml
run_action calculator "$plain" /v1/double
cp "$plain" invalid.toml
printf '\n[product]\nscale = 0\n' >>invalid.toml
for config in "$plain" invalid.toml; do
    if target/debug/preview --config "$config" 2>&1; then exit 1; else test "$?" = 1; fi
done
cp "$plain" preview.toml
printf '\n[product]\nscale = 3\n' >>preview.toml
run_action preview preview.toml /v1/scale
CHECK
