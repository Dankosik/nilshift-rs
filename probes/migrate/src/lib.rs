use probe_db::Error;
use riverqueue_migrate::PostgresMigrator;
use sqlx::{PgPool, postgres::PgPoolOptions};
use std::time::Duration;

pub async fn prepare_queue() -> Result<PgPool, Error> {
    let connected = std::sync::atomic::AtomicBool::new(false);
    let pool = PgPoolOptions::new()
        .max_connections(1)
        .max_lifetime(None)
        .idle_timeout(None)
        .acquire_timeout(Duration::from_secs(3))
        .after_connect(move |conn, _| {
            let replaced = connected.swap(true, std::sync::atomic::Ordering::Relaxed);
            Box::pin(async move {
                if replaced {
                    return Err(sqlx::Error::Protocol("migration session lost".into()));
                }
                sqlx::query("SELECT pg_advisory_lock(30571)")
                    .execute(conn)
                    .await?;
                Ok(())
            })
        })
        .connect_with(probe_db::options("probe_migrate")?)
        .await?;
    let river = PostgresMigrator::new(pool.clone());
    river.migrate_up().await?;
    if !river.validate(None).await?.is_valid() {
        return Err("unexpected queue schema".into());
    }
    Ok(pool)
}

pub async fn apply_service(pool: &PgPool) -> Result<(), Error> {
    sqlx::migrate!().run(pool).await?;
    let verified: bool = sqlx::query_scalar(include_str!("verify.sql"))
        .fetch_one(pool)
        .await?;
    if !verified {
        return Err("migration postconditions failed".into());
    }
    Ok(())
}
