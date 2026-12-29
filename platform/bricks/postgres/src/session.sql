SELECT current_database()::text = $1 AND session_user::text = $2 AND current_user::text = $2
    AND system_user IS NOT DISTINCT FROM 'scram-sha-256:' || $2
    AND EXISTS (SELECT FROM pg_catalog.pg_stat_ssl WHERE pid = pg_backend_pid() AND ssl)
    AND current_setting('search_path') = 'app, pg_temp'
    AND current_schemas(false) = ARRAY['app']::name[]
    AND NOT pg_is_in_recovery() AND ($4 OR NOT current_setting('transaction_read_only')::boolean)
    AND has_database_privilege(d.oid, 'CONNECT')
    AND r.rolcanlogin AND NOT (r.rolsuper OR r.rolcreatedb OR r.rolcreaterole OR r.rolreplication OR r.rolbypassrls)
    AND NOT EXISTS (SELECT FROM pg_catalog.pg_auth_members m WHERE m.member = r.oid)
    AND d.datdba <> r.oid AND NOT has_database_privilege(r.oid, d.oid, 'CREATE,TEMPORARY')
    AND ($3 OR NOT EXISTS (SELECT FROM pg_catalog.pg_shdepend dep
        WHERE dep.dbid = d.oid AND dep.refclassid = 'pg_catalog.pg_authid'::regclass
        AND dep.refobjid = r.oid AND dep.deptype = 'o'))
    AND NOT EXISTS (SELECT FROM pg_catalog.pg_namespace n
        WHERE n.nspowner = r.oid OR (n.nspname NOT IN ('app', 'migrations') AND has_schema_privilege(r.oid, n.oid, 'CREATE')))
    AND has_schema_privilege(r.oid, 'app', 'USAGE')
    AND has_schema_privilege(r.oid, 'app', 'CREATE') = $3
    AND has_schema_privilege(r.oid, 'migrations', 'USAGE') = $3
    AND has_schema_privilege(r.oid, 'migrations', 'CREATE') = $3
FROM pg_catalog.pg_roles r
JOIN pg_catalog.pg_database d ON d.datname = current_database()
WHERE r.rolname = session_user
