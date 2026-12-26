SELECT has_table_privilege('probe_producer', 'commands', 'INSERT')
    AND has_table_privilege('probe_producer', 'commands', 'SELECT')
    AND has_table_privilege('probe_producer', 'river_job', 'SELECT')
    AND (SELECT bool_and(has_column_privilege('probe_producer', 'river_job', col, 'INSERT'))
         FROM unnest(ARRAY['args', 'created_at', 'kind', 'max_attempts', 'metadata',
                           'priority', 'queue', 'scheduled_at', 'state', 'tags',
                           'unique_key', 'unique_states']) col)
    AND has_column_privilege('probe_producer', 'river_job', 'kind', 'UPDATE')
    AND has_sequence_privilege('probe_producer', 'river_job_id_seq', 'USAGE')
    AND has_table_privilege('probe_worker', 'confirmations', 'INSERT')
    AND (SELECT bool_and(has_table_privilege('probe_worker', rel, privilege))
         FROM unnest(ARRAY['river_job', 'river_leader', 'river_queue']) rel
         CROSS JOIN unnest(ARRAY['SELECT', 'UPDATE', 'DELETE']) privilege)
    AND has_table_privilege('probe_worker', 'river_leader', 'INSERT')
    AND has_table_privilege('probe_worker', 'river_queue', 'INSERT')
    AND NOT has_table_privilege('probe_worker', 'commands', 'INSERT')
    AND NOT has_table_privilege('probe_producer', 'river_job', 'DELETE')
    AND NOT EXISTS (
        SELECT FROM pg_index
        WHERE indrelid IN ('commands'::regclass, 'confirmations'::regclass,
                          'river_job'::regclass, 'river_queue'::regclass, 'river_leader'::regclass)
            AND NOT indisvalid
    )
    AND NOT EXISTS (
        SELECT FROM (VALUES ('commands'::regclass, 'request_key'),
                            ('commands'::regclass, 'id'),
                            ('confirmations'::regclass, 'id')) required(rel, col)
        WHERE NOT EXISTS (
            SELECT FROM pg_index i JOIN pg_attribute a
                ON a.attrelid = i.indrelid AND a.attnum = i.indkey[0]
            WHERE i.indrelid = required.rel AND a.attname = required.col
              AND i.indisvalid AND i.indisunique AND i.indimmediate
              AND i.indnkeyatts = 1 AND i.indpred IS NULL
        )
    );
