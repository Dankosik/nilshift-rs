#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
umask 077
export POOL_FILES POOL_PORT
POOL_FILES="$(mktemp -d)"
db=""
cleanup() {
    if [[ -n "$db" ]]; then docker rm -fv "$db" >/dev/null; fi
    rm -rf "$POOL_FILES"
}
trap cleanup EXIT
for role in postgres ledger_app ledger_worker ledger_webhook ledger_migrator; do
    openssl rand -hex 24 > "$POOL_FILES/$role"
done
db="$(POSTGRES_PASSWORD="$(cat "$POOL_FILES/postgres")" docker run -d \
    -p 127.0.0.1::5432 -e POSTGRES_PASSWORD -e POSTGRES_DB=ledger postgres:18.7-bookworm \
    sh -ec '
        if [ ! -f /tmp/server.crt ]; then
            openssl req -x509 -newkey rsa:2048 -nodes -days 1 -subj /CN=PoolTestCA \
                -keyout /tmp/ca.key -out /tmp/ca.pem
            openssl req -new -newkey rsa:2048 -nodes -subj /CN=localhost \
                -keyout /tmp/server.key -out /tmp/server.csr
            echo subjectAltName=IP:127.0.0.1 > /tmp/server.ext
            openssl x509 -req -in /tmp/server.csr -CA /tmp/ca.pem -CAkey /tmp/ca.key \
                -CAcreateserial -days 1 -extfile /tmp/server.ext -out /tmp/server.crt
            openssl req -x509 -newkey rsa:2048 -nodes -days 1 -subj /CN=UnrelatedCA \
                -keyout /dev/null -out /tmp/unrelated.pem
            chown postgres /tmp/server.key
            chmod 600 /tmp/server.key
        fi
        exec docker-entrypoint.sh postgres -c ssl=on -c ssl_cert_file=/tmp/server.crt -c ssl_key_file=/tmp/server.key
    ')"
wait_for_db() {
    local end=$((SECONDS + 40))
    until docker exec "$db" pg_isready -q -h 127.0.0.1 -U postgres -d ledger; do
        if ((SECONDS >= end)); then
            echo "Pool fixture did not become ready in 40 seconds" >&2
            exit 1
        fi
        sleep 0.2
    done
    POOL_PORT="$(docker port "$db" 5432/tcp | cut -d: -f2)"
}
run_storage_tests() {
    local package=$1 suite=$2
    shift 2
    cargo test --locked -p "$package" --features integration --test "$suite" -- "$@" | tee "$POOL_FILES/results"
    grep -Eq '^test result: ok\. [1-9][0-9]* passed' "$POOL_FILES/results"
}

wait_for_db
docker exec "$db" cat /tmp/ca.pem > "$POOL_FILES/ca.pem"
docker exec "$db" cat /tmp/unrelated.pem > "$POOL_FILES/unrelated.pem"
{
    for role in ledger_app ledger_worker ledger_webhook ledger_migrator; do
        printf "CREATE ROLE %s LOGIN PASSWORD '%s';\n" "$role" "$(cat "$POOL_FILES/$role")"
    done
    cat platform/bricks/postgres/tests/roles.sql
} | docker exec -i "$db" psql -X -qAt -U postgres -d ledger -v ON_ERROR_STOP=1
run_storage_tests process-fixture storage

release_password="$(openssl rand -hex 24)"
docker exec -i "$db" psql -X -qAt -U postgres -d postgres -v ON_ERROR_STOP=1 <<SQL
CREATE DATABASE migrate;
REVOKE ALL ON DATABASE migrate FROM PUBLIC;
CREATE ROLE migrate_migrator LOGIN PASSWORD '$release_password';
GRANT CONNECT ON DATABASE migrate TO migrate_migrator;
ALTER ROLE migrate_migrator IN DATABASE migrate SET search_path = app, pg_temp;
\connect migrate
CREATE SCHEMA app;
CREATE SCHEMA migrations;
GRANT USAGE, CREATE ON SCHEMA app, migrations TO migrate_migrator;
SQL
MIGRATE_PORT="$POOL_PORT" MIGRATE_PASSWORD="$release_password" \
    run_storage_tests migrate session --test-threads=1

run_storage_tests postgres pool --skip standby --test-threads=1
docker exec -u postgres "$db" sh -ec '
    cd "$PGDATA"
    touch standby.signal
    sed -i "1i hostssl ledger ledger_webhook all password" pg_hba.conf
'
docker restart "$db" >/dev/null
wait_for_db
run_storage_tests postgres pool --exact standby
