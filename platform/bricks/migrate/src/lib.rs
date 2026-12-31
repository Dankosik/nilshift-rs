mod history;
mod lock;

use futures_util::TryStreamExt;
use lock::MigrationLock;
use sqlx::{
    Connection, PgConnection, Row, SqlSafeStr,
    migrate::{Migration, MigrationType},
    postgres::{PgDatabaseError, PgSeverity},
};
use std::{collections::BTreeSet, fmt};
use tokio::time::{Instant, timeout_at};

#[derive(Clone, Copy)]
pub struct File {
    pub filename: &'static str,
    pub sql: &'static str,
}

#[derive(Clone, Copy)]
pub struct Check {
    pub name: &'static str,
    pub sql: &'static str,
}

pub struct Plan {
    owner: &'static str,
    files: Vec<Migration>,
    checks: Vec<Check>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    Sources,
    History,
    Session,
    Deadline,
    Queue,
    Apply(i64),
    Postcondition(&'static str),
}

#[derive(Debug, PartialEq, Eq)]
pub struct Failure {
    pub applied: usize,
    pub reason: Error,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Sources => f.write_str("migration_sources"),
            Self::History => f.write_str("migration_history"),
            Self::Session => f.write_str("migration_session"),
            Self::Deadline => f.write_str("migration_timeout"),
            Self::Queue => f.write_str("migration_queue"),
            Self::Apply(version) => write!(f, "migration_apply version={version}"),
            Self::Postcondition(name) => write!(f, "migration_postconditions check={name}"),
        }
    }
}

impl std::error::Error for Error {}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} applied={}", self.reason, self.applied)
    }
}

impl std::error::Error for Failure {}

impl Error {
    fn or_session_failure(self, err: sqlx::Error) -> Self {
        match err {
            sqlx::Error::Io(_) | sqlx::Error::Tls(_) | sqlx::Error::Protocol(_) => Self::Session,
            sqlx::Error::Database(err)
                if err
                    .try_downcast_ref::<PgDatabaseError>()
                    .is_some_and(|err| {
                        matches!(err.severity(), PgSeverity::Fatal | PgSeverity::Panic)
                    }) =>
            {
                Self::Session
            }
            _ => self,
        }
    }
}

const INDEXES: Check = Check {
    name: "app_indexes",
    sql: "SELECT NOT EXISTS (
        SELECT FROM pg_catalog.pg_index i
        JOIN pg_catalog.pg_class c ON c.oid = i.indexrelid
        WHERE c.relnamespace = 'app'::regnamespace AND NOT i.indisvalid
    )",
};

impl Plan {
    pub fn new(owner: &'static str, files: &[File], checks: &[Check]) -> Result<Self, Error> {
        if owner.len() > 31 || !identifier(owner) || owner.contains('_') {
            return Err(Error::Sources);
        }
        let mut files = files
            .iter()
            .map(File::migration)
            .collect::<Result<Vec<_>, _>>()?;
        files.sort_unstable_by_key(|file| file.version);
        if files.is_empty()
            || files
                .windows(2)
                .any(|pair| pair[0].version == pair[1].version)
        {
            return Err(Error::Sources);
        }
        let mut names = BTreeSet::new();
        let mut final_checks = Vec::with_capacity(checks.len() + 1);
        for check in std::iter::once(INDEXES).chain(checks.iter().copied()) {
            if !check.name.split('.').all(identifier)
                || !names.insert(check.name)
                || check.sql.trim().is_empty()
            {
                return Err(Error::Sources);
            }
            final_checks.push(check);
        }
        Ok(Self {
            owner,
            files,
            checks: final_checks,
        })
    }

    pub fn filenames(&self) -> impl Iterator<Item = &str> {
        self.files.iter().map(|file| file.description.as_ref())
    }

    pub fn check_names(&self) -> impl Iterator<Item = &'static str> {
        self.checks.iter().map(|check| check.name)
    }

    pub async fn run(&self, conn: PgConnection, deadline: Instant) -> Result<usize, Failure> {
        self.run_with_queue(conn, deadline, async |_| Ok(())).await
    }

    pub async fn run_with_queue(
        &self,
        mut conn: PgConnection,
        deadline: Instant,
        upgrade: impl AsyncFnOnce(&mut PgConnection) -> Result<(), sqlx::Error>,
    ) -> Result<usize, Failure> {
        let mut applied = 0;
        let result = timeout_at(deadline, async {
            let lock = MigrationLock::acquire(&mut conn, self.owner, deadline).await?;
            let pending = history::prepare(&mut conn, &self.files, deadline).await?;
            INDEXES.verify(&mut conn).await?;
            admit(deadline)?;
            upgrade(&mut conn)
                .await
                .map_err(|err| Error::Queue.or_session_failure(err))?;
            lock.verify(&mut conn).await?;
            for file in pending {
                history::apply(&mut conn, file, &lock, deadline).await?;
                applied += 1;
            }
            self.verify_release(&mut conn).await?;
            lock.release(&mut conn).await?;
            conn.close().await.map_err(|_| Error::Session)
        })
        .await
        .unwrap_or(Err(Error::Deadline));
        result
            .map(|()| applied)
            .map_err(|reason| Failure { applied, reason })
    }

    async fn verify_release(&self, conn: &mut PgConnection) -> Result<(), Error> {
        let mut tx = conn
            .begin_with("BEGIN ISOLATION LEVEL REPEATABLE READ READ ONLY")
            .await
            .map_err(|_| Error::Session)?;
        history::verify(&mut tx, &self.files).await?;
        for check in &self.checks {
            check.verify(&mut tx).await?;
        }
        tx.rollback().await.map_err(|_| Error::Session)
    }
}

fn admit(deadline: Instant) -> Result<(), Error> {
    if Instant::now() >= deadline {
        return Err(Error::Deadline);
    }
    Ok(())
}

impl Check {
    async fn verify(&self, conn: &mut PgConnection) -> Result<(), Error> {
        let failed = Error::Postcondition(self.name);
        let mut rows = sqlx::query(self.sql).fetch(conn);
        let row = rows
            .try_next()
            .await
            .map_err(|err| failed.or_session_failure(err))?
            .ok_or(failed)?;
        if row.len() != 1 || !row.try_get::<bool, _>(0).map_err(|_| failed)? {
            return Err(failed);
        }
        if rows
            .try_next()
            .await
            .map_err(|err| failed.or_session_failure(err))?
            .is_some()
        {
            return Err(failed);
        }
        Ok(())
    }
}

fn identifier(text: &str) -> bool {
    text.starts_with(|c: char| c.is_ascii_lowercase())
        && text
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_')
}

impl File {
    fn migration(&self) -> Result<Migration, Error> {
        let (version, slug) = self
            .filename
            .strip_suffix(".sql")
            .and_then(|name| name.split_once('_'))
            .ok_or(Error::Sources)?;
        if version.len() != 5
            || !version.bytes().all(|c| c.is_ascii_digit())
            || !identifier(slug)
            || self.sql.trim().is_empty()
        {
            return Err(Error::Sources);
        }
        let version = version.parse::<i64>().map_err(|_| Error::Sources)?;
        if version == 0 {
            return Err(Error::Sources);
        }
        Ok(Migration::new(
            version,
            self.filename.into(),
            MigrationType::Simple,
            self.sql.into_sql_str(),
            self.sql.lines().next() == Some("-- no-transaction"),
        ))
    }
}
