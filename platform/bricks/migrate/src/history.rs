use crate::{Error, admit};
use futures_util::TryStreamExt;
use sqlx::{
    Connection, Executor, PgConnection,
    migrate::{Migrate, MigrateError, Migration},
};
use tokio::time::Instant;

const LEDGER: &str = "migrations._sqlx_migrations";

pub(super) async fn prepare(
    conn: &mut PgConnection,
    files: &[Migration],
    deadline: Instant,
) -> Result<usize, Error> {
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
    let prefix = match (versions, checksums) {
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
            0
        }
        (true, true) => applied_prefix(&mut tx, files).await?,
        _ => return Err(Error::History),
    };
    admit(deadline)?;
    tx.commit().await.map_err(|_| Error::Session)?;
    Ok(prefix)
}

pub(super) async fn verify(conn: &mut PgConnection, files: &[Migration]) -> Result<(), Error> {
    if applied_prefix(conn, files).await? != files.len() {
        return Err(Error::History);
    }
    Ok(())
}

async fn applied_prefix(conn: &mut PgConnection, files: &[Migration]) -> Result<usize, Error> {
    let initialized: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT FROM migrations.applied_versions WHERE position = 1 AND version = 0)"
    ).fetch_one(&mut *conn).await.map_err(history)?;
    if !initialized {
        return Err(Error::History);
    }
    let mut rows = sqlx::query_as::<_, (i64, bool, String, Vec<u8>)>(
        "SELECT v.version, m.success, m.description, m.checksum
         FROM migrations.applied_versions v FULL JOIN migrations._sqlx_migrations m USING (version)
         WHERE v.version IS DISTINCT FROM 0 OR m.version IS NOT NULL
         ORDER BY v.position",
    )
    .fetch(conn);
    let mut count = 0;
    while let Some((version, success, filename, checksum)) =
        rows.try_next().await.map_err(history)?
    {
        let file = files.get(count).ok_or(Error::History)?;
        if version != file.version
            || !success
            || filename != file.description
            || checksum != file.checksum
        {
            return Err(Error::History);
        }
        count += 1;
    }
    Ok(count)
}

pub(super) async fn apply(
    conn: &mut PgConnection,
    file: &Migration,
    pid: i32,
    deadline: Instant,
) -> Result<(), Error> {
    admit(deadline)?;
    if file.no_tx {
        sqlx::query(file.sql.clone())
            .execute(&mut *conn)
            .await
            .map_err(|err| Error::Apply(file.version).database(err))?;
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
    super::verify_lock(&mut tx, pid).await?;
    admit(deadline)?;
    tx.commit()
        .await
        .map_err(|err| Error::Apply(file.version).database(err))
}

fn migration(err: MigrateError) -> Error {
    match err {
        MigrateError::ExecuteMigration(err, version) => Error::Apply(version).database(err),
        MigrateError::Execute(err) => history(err),
        _ => Error::History,
    }
}

fn history(err: sqlx::Error) -> Error {
    Error::History.database(err)
}
