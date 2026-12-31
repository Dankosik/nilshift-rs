use crate::{Error, admit, lock::MigrationLock};
use futures_util::TryStreamExt;
use sqlx::{
    Connection, Executor, PgConnection,
    migrate::{Migrate, MigrateError, Migration},
};
use tokio::time::Instant;

const LEDGER: &str = "migrations._sqlx_migrations";

pub(super) async fn prepare<'a>(
    conn: &mut PgConnection,
    files: &'a [Migration],
    deadline: Instant,
) -> Result<&'a [Migration], Error> {
    let mut tx = conn
        .begin_with("BEGIN ISOLATION LEVEL REPEATABLE READ")
        .await
        .map_err(|_| Error::Session)?;
    let (versions, checksums, empty): (bool, bool, bool) = sqlx::query_as(
        "SELECT to_regclass('migrations.applied_versions') IS NOT NULL,
                to_regclass('migrations._sqlx_migrations') IS NOT NULL,
                NOT EXISTS (SELECT FROM pg_catalog.pg_depend WHERE refclassid='pg_namespace'::regclass
                    AND refobjid IN ('app'::regnamespace, 'migrations'::regnamespace))"
    ).fetch_one(&mut *tx).await.map_err(history)?;
    let pending = match (versions, checksums) {
        (false, false) if empty => {
            tx.ensure_migrations_table(LEDGER)
                .await
                .map_err(migration)?;
            tx.execute(
                "CREATE TABLE migrations.applied_versions (
                    position bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
                    version bigint NOT NULL UNIQUE CHECK (version >= 0)
                 );
                 INSERT INTO migrations.applied_versions (version) VALUES (0);
                 REVOKE ALL ON migrations.applied_versions, migrations._sqlx_migrations FROM PUBLIC"
            ).await.map_err(history)?;
            files
        }
        (true, true) => pending_files(&mut tx, files).await?,
        _ => return Err(Error::History),
    };
    admit(deadline)?;
    tx.commit().await.map_err(|_| Error::Session)?;
    Ok(pending)
}

pub(super) async fn verify(conn: &mut PgConnection, files: &[Migration]) -> Result<(), Error> {
    if !pending_files(conn, files).await?.is_empty() {
        return Err(Error::History);
    }
    Ok(())
}

async fn pending_files<'a>(
    conn: &mut PgConnection,
    mut remaining: &'a [Migration],
) -> Result<&'a [Migration], Error> {
    let initialized: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT FROM migrations.applied_versions WHERE position = 1 AND version = 0)"
    ).fetch_one(&mut *conn).await.map_err(history)?;
    if !initialized {
        return Err(Error::History);
    }
    type HistoryRow = (Option<i64>, Option<bool>, Option<String>, Option<Vec<u8>>);
    let mut rows = sqlx::query_as::<_, HistoryRow>(
        "SELECT v.version, m.success, m.description, m.checksum
         FROM migrations.applied_versions v FULL JOIN migrations._sqlx_migrations m USING (version)
         WHERE v.version IS DISTINCT FROM 0 OR m.version IS NOT NULL
         ORDER BY v.position",
    )
    .fetch(conn);
    while let Some(row) = rows.try_next().await.map_err(history)? {
        let (Some(version), Some(true), Some(filename), Some(checksum)) = row else {
            return Err(Error::History);
        };
        let (file, rest) = remaining.split_first().ok_or(Error::History)?;
        if version != file.version || filename != file.description || checksum != file.checksum {
            return Err(Error::History);
        }
        remaining = rest;
    }
    Ok(remaining)
}

pub(super) async fn apply(
    conn: &mut PgConnection,
    file: &Migration,
    lock: &MigrationLock,
    deadline: Instant,
) -> Result<(), Error> {
    admit(deadline)?;
    if file.no_tx {
        sqlx::query(file.sql.clone())
            .execute(&mut *conn)
            .await
            .map_err(|err| Error::Apply(file.version).or_session_failure(err))?;
    }
    let mut tx = conn.begin().await.map_err(|_| Error::Session)?;
    if file.no_tx {
        tx.skip(LEDGER, file).await.map_err(migration)?;
    } else {
        tx.apply(LEDGER, file).await.map_err(migration)?;
    }
    sqlx::query("INSERT INTO migrations.applied_versions (version) VALUES ($1)")
        .bind(file.version)
        .execute(&mut *tx)
        .await
        .map_err(history)?;
    lock.verify(&mut tx).await?;
    admit(deadline)?;
    tx.commit()
        .await
        .map_err(|err| Error::Apply(file.version).or_session_failure(err))
}

fn migration(err: MigrateError) -> Error {
    match err {
        MigrateError::ExecuteMigration(err, version) => {
            Error::Apply(version).or_session_failure(err)
        }
        MigrateError::Execute(err) => history(err),
        _ => Error::History,
    }
}

fn history(err: sqlx::Error) -> Error {
    Error::History.or_session_failure(err)
}
