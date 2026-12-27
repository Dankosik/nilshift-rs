#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
cargo build --locked -p probe-migrate -p probe-worker -p probe-producer
bin="$(cargo metadata --locked --format-version 1 --no-deps | jq -r .target_directory)/debug"
export POSTGRES_PASSWORD
POSTGRES_PASSWORD="$(openssl rand -hex 24)"
migrate="$(openssl rand -hex 24)"
producer="$(openssl rand -hex 24)"
worker="$(openssl rand -hex 24)"
db="$(docker run --rm -d -p 127.0.0.1::5432 -e POSTGRES_PASSWORD -e POSTGRES_DB=phase_zero postgres:18.7-bookworm)"
cleanup() {
    for pid in $(jobs -pr); do kill "$pid" 2>/dev/null || true; done
    docker rm -f "$db" >/dev/null
}
trap cleanup EXIT
unset POSTGRES_PASSWORD PGHOSTADDR PGOPTIONS
export PROBE_PORT
PROBE_PORT="$(docker port "$db" 5432/tcp | cut -d: -f2)"
sql() {
    docker exec -i "$db" psql -X -qAt -U postgres -d phase_zero -v ON_ERROR_STOP=1 "$@"
}
ready_deadline=$((SECONDS + 40))
until docker exec "$db" pg_isready -q -h 127.0.0.1 -U postgres -d phase_zero; do
    if ((SECONDS >= ready_deadline)); then
        echo "Test PostgreSQL did not become ready in 40 seconds" >&2
        exit 1
    fi
    sleep 0.2
done
sql <<SQL
REVOKE ALL ON DATABASE phase_zero FROM PUBLIC;
CREATE ROLE probe_migrate LOGIN PASSWORD '$migrate';
CREATE ROLE probe_producer LOGIN PASSWORD '$producer';
CREATE ROLE probe_worker LOGIN PASSWORD '$worker';
GRANT CONNECT ON DATABASE phase_zero TO probe_migrate, probe_producer, probe_worker;
ALTER SCHEMA public OWNER TO probe_migrate;
ALTER DATABASE phase_zero SET statement_timeout = '10s';
ALTER DATABASE phase_zero SET lock_timeout = '5s';
ALTER DATABASE phase_zero SET idle_in_transaction_session_timeout = '15s';
SQL
PROBE_PASSWORD="$migrate" cargo test --locked -p probe-migrate --features integration --test session
migrate_once() {
    PROBE_PASSWORD="$migrate" "$bin"/probe-migrate
}
migrate_once

expect() {
    local actual
    actual="$(sql -c "$1")"
    if [[ "$actual" != "$2" ]]; then
        echo "Expected $2, got $actual for $1" >&2
        exit 1
    fi
}

await_sql() {
    local deadline=$((SECONDS + 35))
    until [[ "$(sql -c "$1")" == "$2" ]]; do
        if ((SECONDS >= deadline)); then
            sql -c "SELECT id, state, attempt, errors FROM river_job"
            expect "$1" "$2"
            return
        fi
        sleep 0.2
    done
}

send() {
    PROBE_PASSWORD="$producer" "$bin"/probe-producer "$@"
}

expect_rejection() {
    local reason="$1" output
    shift
    if output="$(send "$@" 2>&1)" || [[ "$output" != *"$reason"* ]]; then
        echo "Expected producer refusal with $reason" >&2
        exit 1
    fi
}

verify_drift() {
    local error
    sql -c "$1"
    if error="$(migrate_once 2>&1)" || [[ "$error" != *"migration postconditions failed"* ]]; then
        echo "Unexpected verification result after $1" >&2; exit 1
    fi
    sql -c "$2"
}
verify_drift "REVOKE INSERT ON confirmations FROM probe_worker" "GRANT INSERT ON confirmations TO probe_worker"
verify_drift "REVOKE SELECT ON commands FROM probe_producer" "GRANT SELECT ON commands TO probe_producer"
verify_drift "REVOKE UPDATE ON river_job FROM probe_worker" "GRANT UPDATE ON river_job TO probe_worker"
verify_drift "ALTER TABLE commands DROP CONSTRAINT commands_pkey" "ALTER TABLE commands ADD PRIMARY KEY (request_key)"
sql -c "ALTER TABLE commands DROP CONSTRAINT commands_pkey"
expect_rejection 42P10 1 confirm
expect "SELECT count(*) FROM commands" 0
expect "SELECT count(*) FROM river_job" 0
sql -c "ALTER TABLE commands ADD PRIMARY KEY (request_key)"
migrate_once
for role in probe_worker probe_producer; do
    expect "SELECT has_schema_privilege('$role','public','CREATE') OR has_table_privilege('$role','river_migration','INSERT') OR has_table_privilege('$role','_sqlx_migrations','SELECT')" f
done
echo "PASS migration recheck and role separation"

sql -c "REVOKE USAGE ON SEQUENCE river_job_id_seq FROM probe_producer"
expect_rejection 42501 1 confirm
expect "SELECT count(*) FROM commands" 0
expect "SELECT count(*) FROM river_job" 0
sql -c "GRANT USAGE ON SEQUENCE river_job_id_seq TO probe_producer"
sql -c "REVOKE UPDATE (kind) ON river_job FROM probe_producer"
expect_rejection 42501 1 confirm
expect "SELECT count(*) FROM commands" 0
expect "SELECT count(*) FROM river_job" 0
sql -c "GRANT UPDATE (kind) ON river_job TO probe_producer"
send 1 confirm
send 1 confirm
expect_rejection Mismatch 1 cancel
expect "SELECT count(*) FROM commands" 1
expect "SELECT count(*) FROM river_job" 1
expect "SELECT count(*) FROM commands c JOIN river_job j ON c.id=(j.args->>'id')::bigint WHERE c.xmin=j.xmin" 1
send 2 cancel
send 3 fail
echo "PASS enqueue rollback, replay and intent conflict"

PROBE_PASSWORD="$worker" "$bin"/probe-worker alpha &
first=$!
await_sql "SELECT leader_id FROM river_leader" alpha
await_sql "SELECT string_agg(state::text, ',' ORDER BY id) FROM river_job" "completed,cancelled,discarded"
expect "SELECT count(*) FROM confirmations" 1

check_cleanup() {
    sql -c "UPDATE river_job SET finalized_at = now() - interval '30 days' WHERE state IN ('cancelled','discarded','completed')"
    await_sql "SELECT count(*) FROM river_job WHERE state='completed'" 0
    expect "SELECT count(*) FROM river_job WHERE state IN ('discarded','cancelled') AND finalized_at < now() - interval '29 days'" 2
}
check_cleanup
echo "PASS first leader retention with completed cleanup control"

sql -c "SET application_name='probe_block'; BEGIN; LOCK TABLE confirmations IN ACCESS EXCLUSIVE MODE; SELECT pg_sleep(30); ROLLBACK" >/dev/null 2>&1 &
blocker=$!
await_sql "SELECT count(*) FROM pg_stat_activity WHERE application_name='probe_block' AND wait_event='PgSleep'" 1
send 4 confirm
await_sql "SELECT count(*) FROM pg_stat_activity WHERE application_name='probe_worker' AND wait_event_type='Lock' AND query LIKE 'INSERT INTO confirmations%'" 1
kill -KILL "$first"
wait "$first" || [[ $? == 137 ]]
sql -c "SELECT pg_terminate_backend(pid) FROM pg_stat_activity WHERE application_name='probe_block'"
wait "$blocker" || true
expect "SELECT count(*) FROM confirmations" 1
PROBE_PASSWORD="$worker" "$bin"/probe-worker beta &
second=$!
await_sql "SELECT leader_id FROM river_leader" beta
await_sql "SELECT count(*) FROM river_job WHERE state='completed' AND attempt=2" 1
expect "SELECT count(*) FROM confirmations" 2
expect "SELECT count(*) FROM confirmations c JOIN river_job j ON c.id=(j.args->>'id')::bigint WHERE j.state='completed' AND j.attempt=2 AND c.xmin=j.xmin" 1
check_cleanup
kill -TERM "$second"
wait "$second"
echo "PASS crash, new leader, rescue, atomic completion, retention and drain"

if [[ "${1:-}" == "--image" ]]; then
    PROBE_PASSWORD="$producer" docker run --rm --network "container:$db" \
        -e PROBE_PORT=5432 -e PROBE_PASSWORD nilshift-rs:phase0-producer 90 confirm
    expect "SELECT count(*) FROM commands c JOIN river_job j ON c.id=(j.args->>'id')::bigint WHERE c.request_key=90" 1
    echo "PASS nonroot producer image against PostgreSQL"
fi

sql <<'SQL'
CREATE TABLE accepted_requests (id bigint PRIMARY KEY);
INSERT INTO accepted_requests SELECT generate_series(101,104);
INSERT INTO accepted_requests VALUES (106), (107);
ALTER TABLE commands ADD CONSTRAINT accepted_only FOREIGN KEY (request_key)
    REFERENCES accepted_requests (id) DEFERRABLE INITIALLY DEFERRED NOT VALID;
CREATE FUNCTION pause_commit() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    PERFORM pg_advisory_xact_lock(NEW.request_key);
    RETURN NULL;
END $$;
CREATE CONSTRAINT TRIGGER pause_command AFTER INSERT ON commands
    DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION pause_commit();
SQL
PROBE_PASSWORD="$producer" cargo test --locked -p probe-producer --features integration --test recovery -- --test-threads=1
migrate_once
