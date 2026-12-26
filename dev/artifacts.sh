#!/usr/bin/env bash
set -euo pipefail
export LC_ALL=C
cd "$(dirname "$0")/.."
out="$(cargo metadata --locked --no-deps --format-version 1 | jq -r .target_directory)/release"
mkdir -p "$out"
case "$(uname -s)" in
Darwin) map_flag="-map" ;;
Linux) map_flag="-Map" ;;
*)
    echo "Use the native macOS or Linux linker" >&2; exit 1
    ;;
esac
for role in producer worker migrate; do
    name="probe-$role"
    file="$out/$name"
    cargo tree --locked -p "$name" -e normal >"$file.tree"
    cargo rustc --release --locked -p "$name" --bin "$name" -- -C "link-arg=-Wl,$map_flag,$file.map"
    test -s "$file.map"
    nm "$file" >"$file.symbols"
    strings "$file" >"$file.strings"
    test -s "$file.symbols"
    echo "$name"
    grep -m1 'riverqueue-migrate v' "$file.tree"
    if [[ "$role" == migrate ]]; then
        grep -q PostgresMigrator "$file.symbols"
        grep -q 'CREATE TABLE commands' "$file.strings"
        grep -q 'CREATE TABLE .*river_job(' "$file.strings"
    else
        if grep -q PostgresMigrator "$file.symbols" || grep -Eq 'CREATE TABLE (commands|.*river_job\()' "$file.strings"; then
            echo "Unexpected migration payload in $name" >&2
            exit 1
        fi
    fi
    if [[ "$role" == worker ]]; then
        grep -Eq 'rescue_batch_postgres|job_rescue_many' "$file.symbols"
    elif grep -Eq 'rescue_batch_postgres|job_rescue_many' "$file.symbols"; then
        echo "Unexpected queue rescue code in $name" >&2
        exit 1
    fi
    echo "PASS $role artifact markers"
done
