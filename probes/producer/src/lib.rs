use probe_db::Error;
use probe_job::{Action, Delivery};
use riverqueue::{Client, InsertOpts};
use sqlx::{Acquire, PgPool, Postgres, Transaction};
use std::time::Duration;
use tokio::{sync::oneshot, task::JoinSet, time::timeout};

#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    Created(i64),
    Replay(i64),
    Mismatch,
    RolledBack,
    CommitUnknown,
}

pub type Reply = oneshot::Receiver<Result<Outcome, Error>>;

#[derive(Debug)]
pub struct UnobservedWriteOutcome;

impl std::fmt::Display for UnobservedWriteOutcome {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("unobserved write outcome")
    }
}

impl std::error::Error for UnobservedWriteOutcome {}

pub struct Commands {
    pool: PgPool,
    queue: Client,
    active: JoinSet<Result<(), Error>>,
}

impl Commands {
    pub fn new(pool: PgPool) -> Result<Self, Error> {
        let queue = Client::builder(pool.clone()).build()?;
        Ok(Self {
            pool,
            queue,
            active: JoinSet::new(),
        })
    }

    pub fn submit(&mut self, key: i64, action: Action) -> Result<Reply, Error> {
        while let Some(done) = self.active.try_join_next() {
            done??;
        }
        if self.active.len() >= 4 {
            return Err("at capacity".into());
        }
        let (send, receive) = oneshot::channel();
        let pool = self.pool.clone();
        let queue = self.queue.clone();
        self.active.spawn(async move {
            let result = execute(&pool, &queue, key, action, &send).await;
            match send.send(result) {
                Err(Ok(Outcome::CommitUnknown) | Err(_)) => Err(UnobservedWriteOutcome.into()),
                _ => Ok(()),
            }
        });
        Ok(receive)
    }

    pub async fn drain(mut self) -> Result<(), Error> {
        timeout(Duration::from_secs(15), async {
            let mut result = Ok(());
            while let Some(done) = self.active.join_next().await {
                result = result.and(done.map_err(Error::from).flatten());
            }
            result
        })
        .await?
    }
}

async fn execute(
    pool: &PgPool,
    queue: &Client,
    key: i64,
    action: Action,
    reply: &oneshot::Sender<Result<Outcome, Error>>,
) -> Result<Outcome, Error> {
    let mut conn = pool.acquire().await?;
    let mut tx = conn.begin().await?;
    let staged = stage(&mut tx, queue, key, action).await?;
    if !matches!(staged, Outcome::Created(_)) || reply.is_closed() {
        tx.rollback().await?;
        return Ok(if reply.is_closed() {
            Outcome::RolledBack
        } else {
            staged
        });
    }
    match timeout(Duration::from_secs(5), tx.commit()).await {
        Ok(Ok(())) => Ok(staged),
        Ok(Err(sqlx::Error::Database(ref error)))
            if error.is_foreign_key_violation()
                || error.is_unique_violation()
                || matches!(error.code().as_deref(), Some("40001" | "40P01")) =>
        {
            Ok(Outcome::RolledBack)
        }
        _ => {
            conn.close_on_drop();
            Ok(Outcome::CommitUnknown)
        }
    }
}

async fn stage(
    tx: &mut Transaction<'_, Postgres>,
    queue: &Client,
    key: i64,
    action: Action,
) -> Result<Outcome, Error> {
    let id = sqlx::query_scalar::<_, i64>(
        "INSERT INTO commands(request_key,action) VALUES($1,$2) ON CONFLICT (request_key) DO NOTHING RETURNING id"
    ).bind(key).bind(action.name()).fetch_optional(&mut **tx).await?;
    let Some(id) = id else {
        let (id, original): (i64, String) =
            sqlx::query_as("SELECT id, action FROM commands WHERE request_key=$1")
                .bind(key)
                .fetch_one(&mut **tx)
                .await?;
        return Ok(if original == action.name() {
            Outcome::Replay(id)
        } else {
            Outcome::Mismatch
        });
    };
    let attempts = if action == Action::Fail { 1 } else { 4 };
    queue
        .insert(Delivery { id, action })
        .opts(InsertOpts::default().with_max_attempts(attempts))
        .tx(tx)
        .await?;
    Ok(Outcome::Created(id))
}
