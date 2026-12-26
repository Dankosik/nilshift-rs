use probe_db::Error;
use riverqueue_migrate::PostgresMigrator;

#[tokio::main]
async fn main() -> Result<(), Error> {
    let pool = probe_migrate::session().await?;
    let river = PostgresMigrator::new(pool.clone());
    river.migrate_up().await?;
    if !river.validate(None).await?.is_valid() {
        return Err("unexpected queue schema".into());
    }
    sqlx::migrate!().run(&pool).await?;
    let verified: bool = sqlx::query_scalar(
        "SELECT has_table_privilege('probe_producer','commands','INSERT')
            AND (SELECT bool_and(has_column_privilege('probe_producer','river_job',col,'INSERT'))
                FROM unnest(ARRAY['args','created_at','kind','max_attempts','metadata','priority','queue','scheduled_at','state','tags','unique_key','unique_states']) col)
            AND has_column_privilege('probe_producer','river_job','kind','UPDATE')
            AND has_sequence_privilege('probe_producer','river_job_id_seq','USAGE')
            AND has_table_privilege('probe_worker','confirmations','INSERT')
            AND NOT has_table_privilege('probe_worker','commands','INSERT')
            AND NOT has_table_privilege('probe_producer','river_job','DELETE')
            AND NOT EXISTS (SELECT FROM pg_index WHERE NOT indisvalid)"
    ).fetch_one(&pool).await?;
    pool.close().await;
    if !verified {
        return Err("migration postconditions failed".into());
    }
    Ok(())
}
