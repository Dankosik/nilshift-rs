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
inspect() {
    local name="$1" file="$2" features="${3:-}"
    cargo tree --locked -p "$name" --features "$features" -e normal -f '{p} features={f}' >"$file.tree"
    cargo rustc --release --locked -p "$name" --bin "$name" --features "$features" -- -C "link-arg=-Wl,$map_flag,$file.map"
    if [[ "$file" != "$out/$name" ]]; then
        cp "$out/$name" "$file"
    fi
    test -s "$file.map"
    nm "$file" >"$file.symbols"
    strings "$file" >"$file.strings"
    test -s "$file.symbols"
    echo "$file"
}

for role in producer worker migrate; do
    name="probe-$role"
    file="$out/$name"
    inspect "$name" "$file"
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

reject() {
    if grep -Eq "$1" "$2"; then
        echo "Unexpected $1 in $2" >&2
        exit 1
    fi
}

for profile in minimal tls otlp; do
    case "$profile" in
        minimal) features="" ;;
        tls) features=tls ;;
        otlp) features=otlp,tls ;;
    esac
    file="$out/standalone-$profile"
    inspect standalone "$file" "$features"
    grep -E "http-api v.* features=$features$" "$file.tree"
    grep -q http_api "$file.symbols"
    grep -q '/v1/double' "$file.strings"
    reject ' ((postgres|migrate|proc) v|sqlx|riverqueue|jsonwebtoken|async-nats|rdkafka|lapin|probe-|process-fixture)|/probes/' "$file.tree"
    reject 'sqlx|riverqueue|jsonwebtoken|async_nats|rdkafka|lapin|PostgresMigrator|process_fixture' "$file.symbols"
    reject 'CREATE TABLE (commands|.*river_job\(|migrations\.applied_versions)|migrations\._sqlx_migrations' "$file.strings"

    if [[ "$profile" == minimal ]]; then
        reject ' (tls |rustls|tokio-rustls|x509-parser|aws-lc-|ring )' "$file.tree"
        reject 'server_config|rustls|aws_lc|x509_parser' "$file.symbols"
    else
        grep -q ' tls v' "$file.tree"
        grep -q ' rustls v.*features=.*aws_lc_rs' "$file.tree"
        grep -q 'server_config' "$file.symbols"
    fi
    if [[ "$profile" == otlp ]]; then
        grep -q ' opentelemetry-otlp v.*features=.*http-json' "$file.tree"
        grep -q opentelemetry_otlp "$file.symbols"
    else
        reject ' (opentelemetry-(otlp|http|proto)|reqwest) v' "$file.tree"
        reject 'opentelemetry_otlp|reqwest' "$file.symbols"
    fi
    echo "PASS standalone $profile artifact markers"
done
