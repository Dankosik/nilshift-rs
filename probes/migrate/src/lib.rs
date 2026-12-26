use probe_db::Error;
use sqlx::{PgPool, postgres::PgPoolOptions};
use std::time::Duration;

pub async fn session() -> Result<PgPool, Error> {
    let connected = std::sync::atomic::AtomicBool::new(false);
    Ok(PgPoolOptions::new()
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
        .await?)
}
