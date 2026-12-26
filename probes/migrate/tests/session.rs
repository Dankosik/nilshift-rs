#![cfg(feature = "integration")]

use probe_db::Error;
use sqlx::{Connection, PgConnection};
use std::time::Duration;

#[tokio::test]
async fn migrated_session_cannot_be_replaced_after_lock_loss() -> Result<(), Error> {
    let mut observer = PgConnection::connect_with(&probe_db::options("probe_migrate")?).await?;
    let first = probe_migrate::session().await?;
    let pid: i32 = sqlx::query_scalar("SELECT pg_backend_pid()")
        .fetch_one(&first)
        .await?;
    let second = tokio::spawn(probe_migrate::session());
    tokio::time::timeout(Duration::from_secs(2), async {
        while !sqlx::query_scalar::<_, bool>("SELECT EXISTS (SELECT FROM pg_locks WHERE locktype = 'advisory' AND objid = 30571 AND NOT granted)")
            .fetch_one(&mut observer).await? {
            tokio::task::yield_now().await;
        }
        Ok::<_,sqlx::Error>(())
    }).await??;
    assert!(
        sqlx::query_scalar::<_, bool>("SELECT pg_terminate_backend($1, 1000)")
            .bind(pid)
            .fetch_one(&mut observer)
            .await?
    );
    let next = second.await??;
    sqlx::query("CREATE TEMP TABLE lock_winner(id int)")
        .execute(&next)
        .await?;
    next.close().await;
    assert!(
        sqlx::query("CREATE TABLE forbidden_replacement(id int)")
            .execute(&first)
            .await
            .is_err()
    );
    let absent: bool = sqlx::query_scalar("SELECT to_regclass('forbidden_replacement') IS NULL")
        .fetch_one(&mut observer)
        .await?;
    assert!(absent);
    first.close().await;
    Ok(())
}
