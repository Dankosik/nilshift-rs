use std::{
    cell::Cell, fmt, future::poll_fn, mem::DropGuard, net::SocketAddr, task::Poll, time::Duration,
};

use sqlx::{
    ConnectOptions, Connection, PgConnection, PgPool, Postgres, Transaction,
    pool::PoolConnection,
    postgres::{PgArguments, PgConnectOptions, PgPoolOptions, PgSslMode},
    query::QueryScalar,
    types::Text,
};
use tokio::time::{Instant, timeout, timeout_at};
use tokio_util::sync::CancellationToken;

pub struct Config<'a> {
    pub address: SocketAddr,
    pub database: &'a str,
    pub user: &'a str,
    pub password: config::Secret,
    pub roots: tls::Roots,
    pub timeouts: Timeouts,
}

#[derive(Clone, Copy, Default)]
pub struct Timeouts {
    pub connect_ms: u32,
    pub lock_ms: u32,
    pub statement_ms: u32,
    pub idle_in_transaction_ms: u32,
}

#[derive(Clone, Copy, Default)]
pub struct WriteTimeouts {
    pub lock_ms: u32,
    pub statement_ms: u32,
}

#[derive(Clone, Copy, Debug)]
pub enum Purpose {
    Application,
    AuthoritativeRead,
    Worker,
    Webhook,
}

#[derive(Clone, Copy, Debug)]
pub enum Access {
    Read,
    Write,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum Error {
    Config(&'static str),
    AlreadyInTransaction,
    Cancelled,
    Deadline,
    AcquireTimeout,
    Timeout,
    Trust,
    Authentication,
    Target,
    Unavailable,
}

impl fmt::Display for Error {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_str(match self {
            Self::Config(field) => {
                return write!(
                    out,
                    "configuration_invalid component=postgres field={field}"
                );
            }
            Self::AlreadyInTransaction => "postgres_already_in_transaction",
            Self::Cancelled => "postgres_cancelled",
            Self::Deadline => "postgres_deadline",
            Self::AcquireTimeout => "postgres_acquire_timeout",
            Self::Timeout => "postgres_timeout",
            Self::Trust => "postgres_trust_failed",
            Self::Authentication => "postgres_authentication_failed",
            Self::Target => "postgres_target",
            Self::Unavailable => "postgres_unavailable",
        })
    }
}

impl std::error::Error for Error {}

impl Config<'_> {
    pub async fn open_pool(
        self,
        owner: &str,
        purpose: Purpose,
        max_connections: u32,
        deadline: Instant,
        cancel: &CancellationToken,
    ) -> Result<PgPool, Error> {
        active(deadline, cancel)?;
        let target = self.prepare(owner, Some((purpose, max_connections)))?;
        let session = target.session;
        let pool = PgPoolOptions::new()
            .max_connections(max_connections)
            .acquire_timeout(target.connect)
            .after_connect(move |conn, _| {
                let session = session.clone();
                Box::pin(async move {
                    if let Err(error) = session.verify(conn).await {
                        let _ = SESSION_REJECTION.try_with(|slot| slot.set(Some(error)));
                        return Err(sqlx::Error::Configuration(error.into()));
                    }
                    Ok(())
                })
            });
        acquire(deadline, cancel, pool.connect_with(target.options)).await
    }

    pub async fn connect_migrator(
        self,
        owner: &str,
        deadline: Instant,
        cancel: &CancellationToken,
    ) -> Result<PgConnection, Error> {
        active(deadline, cancel)?;
        let target = self.prepare(owner, None)?;
        wait(deadline, cancel, async {
            let mut connection = timeout(target.connect, target.options.connect())
                .await
                .map_err(|_| Error::Timeout)?
                .map_err(classify)?;
            target.session.verify(&mut connection).await?;
            Ok(connection)
        })
        .await
    }

    fn prepare(self, owner: &str, pool: Option<(Purpose, u32)>) -> Result<Target, Error> {
        if !owner.as_bytes().first().is_some_and(u8::is_ascii_lowercase)
            || owner.len() > 31
            || !owner
                .bytes()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        {
            return Err(Error::Config("owner"));
        }
        if self.database != owner {
            return Err(Error::Config("database"));
        }
        let (role, mode) = match pool.map(|(purpose, _)| purpose) {
            Some(Purpose::Application) => ("app", SessionMode::Writable),
            Some(Purpose::AuthoritativeRead) => ("app", SessionMode::ReadOnlyAllowed),
            Some(Purpose::Worker) => ("worker", SessionMode::Writable),
            Some(Purpose::Webhook) => ("webhook", SessionMode::Writable),
            None => ("migrator", SessionMode::Migrator),
        };
        let login = format!("{owner}_{role}");
        if self.user != login {
            return Err(Error::Config("user"));
        }
        if !self.address.ip().is_loopback() || self.address.port() == 0 {
            return Err(Error::Config("address"));
        }
        if std::env::vars_os().any(|(key, _)| key.as_encoded_bytes().starts_with(b"PG")) {
            return Err(Error::Config("environment"));
        }
        if pool.is_some_and(|(_, limit)| !(1..(1 << 18)).contains(&limit)) {
            return Err(Error::Config("max_connections"));
        }
        let timeouts = self.timeouts.resolve(mode)?;
        let mut options = PgConnectOptions::new_without_pgpass()
            .host(&self.address.ip().to_string())
            .port(self.address.port())
            .database(owner)
            .username(&login)
            .password(self.password.expose())
            .ssl_mode(PgSslMode::VerifyFull)
            .ssl_root_cert_from_pem(self.roots.into_pem())
            .disable_statement_logging()
            .options([
                ("lock_timeout", timeouts.lock_ms),
                ("statement_timeout", timeouts.statement_ms),
            ]);
        if let Some(idle) = timeouts.idle_ms {
            options = options.options([("idle_in_transaction_session_timeout", idle)]);
        }
        Ok(Target {
            options,
            connect: timeouts.connect,
            session: Session {
                database: owner.into(),
                login,
                mode,
            },
        })
    }
}

pub async fn checkout(
    pool: &PgPool,
    deadline: Instant,
    cancel: &CancellationToken,
) -> Result<PoolConnection<Postgres>, Error> {
    let checked = acquire(deadline, cancel, async {
        let conn = pool.acquire().await?;
        Ok(DropGuard::new(conn, |conn| drop(conn.detach())))
    })
    .await?;
    Ok(DropGuard::dismiss(checked))
}

pub async fn check_access(
    pool: &PgPool,
    access: Access,
    predicate: QueryScalar<'_, Postgres, bool, PgArguments>,
    deadline: Instant,
    cancel: &CancellationToken,
) -> Result<(), Error> {
    let mut conn = checkout(pool, deadline, cancel).await?;
    let result = wait(deadline, cancel, async {
        let mut tx = conn.begin_with("BEGIN ISOLATION LEVEL REPEATABLE READ")
            .await.map_err(classify)?;
        active(deadline, cancel)?;
        let target_supports_access: bool = sqlx::query_scalar(
            "SELECT NOT pg_is_in_recovery() AND ($1 OR NOT current_setting('transaction_read_only')::boolean)"
        )
        .bind(matches!(access, Access::Read))
        .fetch_one(&mut *tx)
        .await.map_err(classify)?;
        if !target_supports_access {
            return Err(Error::Target);
        }
        active(deadline, cancel)?;
        let allowed = predicate.fetch_one(&mut *tx).await.map_err(classify)?;
        tx.rollback().await.map_err(classify)?;
        allowed.then_some(()).ok_or(Error::Target)
    }).await;
    release(conn, deadline, cancel).await?;
    result
}

impl WriteTimeouts {
    pub async fn begin<'c>(
        self,
        conn: &'c mut PgConnection,
        deadline: Instant,
        cancel: &CancellationToken,
    ) -> Result<Transaction<'c, Postgres>, Error> {
        wait(deadline, cancel, async {
            let lock = millis("write_lock_ms", self.lock_ms, 650, 60_000)?;
            let statement = millis("write_statement_ms", self.statement_ms, 750, 300_000)?;
            if conn.is_in_transaction() {
                return Err(Error::AlreadyInTransaction);
            }
            let mut tx = conn.begin_with("BEGIN ISOLATION LEVEL READ COMMITTED")
                .await.map_err(classify)?;
            active(deadline, cancel)?;
            let writable: bool = sqlx::query_scalar(
                "SELECT NOT pg_is_in_recovery() AND NOT current_setting('transaction_read_only')::boolean,
                    set_config('lock_timeout', $1, true), set_config('statement_timeout', $2, true)"
            )
            .bind(Text(lock))
            .bind(Text(statement))
            .fetch_one(&mut *tx)
            .await.map_err(classify)?;
            writable.then_some(tx).ok_or(Error::Target)
        }).await
    }
}

pub async fn release(
    mut conn: PoolConnection<Postgres>,
    deadline: Instant,
    cancel: &CancellationToken,
) -> Result<(), Error> {
    let returning = conn.return_to_pool();
    wait(deadline, cancel, async {
        returning.await;
        Ok(())
    })
    .await
}

pub async fn close(pool: &PgPool, deadline: Instant) -> Result<(), Error> {
    timeout_at(deadline, pool.close())
        .await
        .map_err(|_| Error::Deadline)
}

struct Target {
    options: PgConnectOptions,
    connect: Duration,
    session: Session,
}

#[derive(Clone)]
struct Session {
    database: String,
    login: String,
    mode: SessionMode,
}

#[derive(Clone, Copy)]
enum SessionMode {
    Writable,
    ReadOnlyAllowed,
    Migrator,
}

impl Session {
    async fn verify(&self, conn: &mut PgConnection) -> Result<(), Error> {
        let (migration, allow_read_only) = match self.mode {
            SessionMode::Writable => (false, false),
            SessionMode::ReadOnlyAllowed => (false, true),
            SessionMode::Migrator => (true, false),
        };
        let check = sqlx::query_scalar::<_, bool>(include_str!("session.sql"))
            .bind(&self.database)
            .bind(&self.login)
            .bind(migration)
            .bind(allow_read_only)
            .fetch_one(conn);
        let valid = timeout(Duration::from_millis(250), check)
            .await
            .map_err(|_| Error::Timeout)?
            .map_err(classify)?;
        valid.then_some(()).ok_or(Error::Target)
    }
}

struct ResolvedTimeouts {
    connect: Duration,
    lock_ms: u32,
    statement_ms: u32,
    idle_ms: Option<u32>,
}

impl Timeouts {
    fn resolve(self, mode: SessionMode) -> Result<ResolvedTimeouts, Error> {
        let (lock_default, statement_default, idle_default) = match mode {
            SessionMode::Writable | SessionMode::ReadOnlyAllowed => (75, 250, Some(2000)),
            SessionMode::Migrator => (25, 5000, None),
        };
        let connect_ms = millis("connect_ms", self.connect_ms, 500, 60_000)?;
        let lock_ms = millis("lock_ms", self.lock_ms, lock_default, 60_000)?;
        let statement_ms = millis(
            "statement_ms",
            self.statement_ms,
            statement_default,
            300_000,
        )?;
        let idle_ms = match self.idle_in_transaction_ms {
            0 => idle_default,
            value => Some(millis("idle_in_transaction_ms", value, 0, 300_000)?),
        };
        Ok(ResolvedTimeouts {
            connect: Duration::from_millis(connect_ms.into()),
            lock_ms,
            statement_ms,
            idle_ms,
        })
    }
}

fn millis(field: &'static str, value: u32, default: u32, max: u32) -> Result<u32, Error> {
    match value {
        0 => Ok(default),
        v if v <= max => Ok(v),
        _ => Err(Error::Config(field)),
    }
}

fn active(deadline: Instant, cancel: &CancellationToken) -> Result<(), Error> {
    if cancel.is_cancelled() {
        return Err(Error::Cancelled);
    }
    if Instant::now() >= deadline {
        return Err(Error::Deadline);
    }
    Ok(())
}

tokio::task_local! {
    static SESSION_REJECTION: Cell<Option<Error>>;
}

async fn acquire<T>(
    deadline: Instant,
    cancel: &CancellationToken,
    connection: impl Future<Output = sqlx::Result<T>>,
) -> Result<T, Error> {
    let mut connection = std::pin::pin!(connection);
    let checked = poll_fn(|cx| {
        let result = connection.as_mut().poll(cx);
        match SESSION_REJECTION.with(Cell::take) {
            Some(error) => Poll::Ready(Err(error)),
            None => result.map_err(classify),
        }
    });
    wait(
        deadline,
        cancel,
        SESSION_REJECTION.scope(Cell::new(None), checked),
    )
    .await
}

async fn wait<T>(
    deadline: Instant,
    cancel: &CancellationToken,
    work: impl Future<Output = Result<T, Error>>,
) -> Result<T, Error> {
    active(deadline, cancel)?;
    let result = tokio::select! {
        biased;
        _ = cancel.cancelled() => Err(Error::Cancelled),
        result = timeout_at(deadline, work) => result.unwrap_or(Err(Error::Deadline)),
    };
    active(deadline, cancel)?;
    result
}

fn classify(error: sqlx::Error) -> Error {
    match error {
        sqlx::Error::PoolTimedOut => Error::AcquireTimeout,
        sqlx::Error::Tls(_) => Error::Trust,
        sqlx::Error::Io(e) if e.kind() == std::io::ErrorKind::InvalidData => Error::Trust,
        sqlx::Error::Database(e) => match e.code().as_deref() {
            Some("28P01" | "28000") => Error::Authentication,
            Some("57014") => Error::Timeout,
            Some(
                "42501" | "25006" | "42P10" | "42703" | "42704" | "42883" | "42P01" | "3F000"
                | "42804",
            ) => Error::Target,
            _ => Error::Unavailable,
        },
        _ => Error::Unavailable,
    }
}
