use std::time::Duration;

use sqlx::PgConnection;
use tokio::time::{Instant, sleep};

use crate::{Error, admit};

const KEY: u32 = 4_097_083_626;

pub(super) struct MigrationLock {
    pid: i32,
}

impl MigrationLock {
    pub(super) async fn acquire(
        conn: &mut PgConnection,
        owner: &str,
        deadline: Instant,
    ) -> Result<Self, Error> {
        loop {
            admit(deadline)?;
            let (pid, acquired): (i32, bool) = sqlx::query_as(
                "SELECT pg_backend_pid(), pg_try_advisory_lock($1)
                 WHERE current_database()::text = $2 AND session_user::text = $2 || '_migrator'
                   AND current_user = session_user AND current_setting('search_path') = 'app, pg_temp'
                   AND current_schemas(false) = ARRAY['app']::name[]
                   AND NOT pg_is_in_recovery() AND NOT current_setting('transaction_read_only')::boolean",
            )
            .bind(i64::from(KEY))
            .bind(owner)
            .fetch_one(&mut *conn)
            .await
            .map_err(|_| Error::Session)?;
            if acquired {
                return Ok(Self { pid });
            }
            sleep(Duration::from_secs(1)).await;
        }
    }

    pub(super) async fn verify(&self, conn: &mut PgConnection) -> Result<(), Error> {
        let held: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT FROM pg_catalog.pg_locks
            WHERE pid = pg_backend_pid() AND pid = $1 AND locktype = 'advisory'
            AND classid = 0 AND objid::bigint = $2 AND objsubid = 1
            AND mode = 'ExclusiveLock' AND granted)",
        )
        .bind(self.pid)
        .bind(i64::from(KEY))
        .fetch_one(conn)
        .await
        .map_err(|_| Error::Session)?;
        held.then_some(()).ok_or(Error::Session)
    }

    pub(super) async fn release(self, conn: &mut PgConnection) -> Result<(), Error> {
        let unlocked: bool = sqlx::query_scalar("SELECT pg_advisory_unlock($1)")
            .bind(i64::from(KEY))
            .fetch_one(conn)
            .await
            .map_err(|_| Error::Session)?;
        unlocked.then_some(()).ok_or(Error::Session)
    }
}
