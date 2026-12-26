SET LOCAL lock_timeout = '5s';
SET LOCAL statement_timeout = '10s';

CREATE TABLE commands (
    request_key bigint PRIMARY KEY,
    action text NOT NULL,
    id bigint GENERATED ALWAYS AS IDENTITY UNIQUE NOT NULL
);

CREATE TABLE confirmations (
    id bigint PRIMARY KEY REFERENCES commands(id)
);

GRANT SELECT, INSERT ON commands TO probe_producer;
GRANT SELECT, INSERT (args, created_at, kind, max_attempts, metadata, priority, queue, scheduled_at, state, tags, unique_key, unique_states), UPDATE (kind)
    ON river_job TO probe_producer;
GRANT USAGE ON SEQUENCE river_job_id_seq TO probe_producer;
GRANT INSERT ON confirmations TO probe_worker;
GRANT SELECT, UPDATE, DELETE ON river_job TO probe_worker;
GRANT SELECT, INSERT, UPDATE, DELETE ON river_leader, river_queue TO probe_worker;
