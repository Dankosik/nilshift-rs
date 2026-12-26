#![cfg(feature = "integration")]

use probe_db::Error;
use probe_job::Action;
use probe_producer::{Commands, Outcome};
use sqlx::{PgPool, postgres::PgPoolOptions};
use std::time::Duration;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    sync::oneshot,
    task::JoinHandle,
    time::timeout,
};

async fn connect() -> Result<PgPool, Error> {
    Ok(PgPoolOptions::new()
        .max_connections(5)
        .connect_with(probe_db::options("probe_producer")?)
        .await?)
}

async fn wait_for(pool: &PgPool, query: &'static str, key: i64) -> Result<(), Error> {
    timeout(Duration::from_secs(3), async {
        while !sqlx::query_scalar::<_, bool>(query)
            .bind(key)
            .fetch_one(pool)
            .await?
        {
            tokio::task::yield_now().await;
        }
        Ok::<_, Error>(())
    })
    .await
    .map_err(|_| format!("wait expired at {query}"))?
}

async fn row(pool: &PgPool, key: i64) -> Result<(i64, i64), Error> {
    Ok(sqlx::query_as(
        "SELECT c.id, count(j.id) FROM commands c LEFT JOIN river_job j ON (j.args->>'id')::bigint=c.id
         WHERE c.request_key=$1 GROUP BY c.id"
    ).bind(key).fetch_one(pool).await?)
}

async fn lock(
    pool: &PgPool,
    key: i64,
) -> Result<sqlx::Transaction<'static, sqlx::Postgres>, Error> {
    let mut tx = pool.begin().await?;
    sqlx::query("SELECT pg_advisory_xact_lock($1)")
        .bind(key)
        .execute(&mut *tx)
        .await?;
    Ok(tx)
}

const COMMIT_BLOCKED: &str = "SELECT EXISTS(SELECT FROM pg_locks l JOIN pg_stat_activity a USING(pid)
    WHERE l.locktype='advisory' AND l.objid::bigint=$1 AND NOT l.granted AND a.query LIKE 'COMMIT%')";

#[tokio::test]
async fn one_winner_despite_overlapping_clients() -> Result<(), Error> {
    let pool = connect().await?;
    let held = lock(&pool, 101).await?;
    let mut commands = Commands::new(pool.clone())?;
    let first = commands.submit(101, Action::Confirm)?;
    wait_for(&pool, COMMIT_BLOCKED, 101).await?;
    let second = commands.submit(101, Action::Confirm)?;
    wait_for(
        &pool,
        "SELECT EXISTS(SELECT FROM pg_stat_activity a
         JOIN pg_locks l ON l.pid=ANY(pg_blocking_pids(a.pid))
         WHERE a.usename=current_user AND a.wait_event='transactionid'
           AND a.query LIKE 'INSERT INTO commands%' AND l.locktype='advisory'
           AND l.objid::bigint=$1 AND NOT l.granted)",
        101,
    )
    .await?;
    held.commit().await?;
    commands.drain().await?;
    let (id, jobs) = row(&pool, 101).await?;
    assert_eq!(jobs, 1);
    assert_eq!(first.await??, Outcome::Created(id));
    assert_eq!(second.await??, Outcome::Replay(id));
    pool.close().await;
    Ok(())
}

#[tokio::test]
async fn disconnected_caller_does_not_cancel_commit_or_escape_drain() -> Result<(), Error> {
    let pool = connect().await?;
    let held = lock(&pool, 102).await?;
    let mut commands = Commands::new(pool.clone())?;
    let reply = commands.submit(102, Action::Confirm)?;
    wait_for(&pool, COMMIT_BLOCKED, 102).await?;
    drop(reply);
    let drain = commands.drain();
    tokio::pin!(drain);
    assert!(
        std::future::poll_fn(|cx| std::task::Poll::Ready(drain.as_mut().poll(cx)))
            .await
            .is_pending()
    );
    held.commit().await?;
    drain.await?;
    assert_eq!(row(&pool, 102).await?.1, 1);
    pool.close().await;
    Ok(())
}

#[tokio::test]
async fn deferred_constraint_rejection_rolls_back_both_rows() -> Result<(), Error> {
    let db = connect().await?;
    let jobs: i64 = sqlx::query_scalar("SELECT count(*) FROM river_job")
        .fetch_one(&db)
        .await?;
    let mut commands = Commands::new(db.clone())?;
    let result = commands.submit(105, Action::Confirm)?;
    commands.drain().await?;
    assert_eq!(result.await??, Outcome::RolledBack);
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM commands WHERE request_key=105")
            .fetch_one(&db)
            .await?,
        0
    );
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM river_job")
            .fetch_one(&db)
            .await?,
        jobs
    );
    db.close().await;
    Ok(())
}

struct Gate {
    pool: PgPool,
    pid: i32,
    pause: oneshot::Sender<()>,
    paused: oneshot::Receiver<()>,
    resume: oneshot::Sender<()>,
    task: JoinHandle<std::io::Result<()>>,
}

impl Gate {
    async fn open() -> Result<Self, Error> {
        let options = probe_db::options("probe_producer")?;
        let upstream = options.get_port();
        let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
        let port = listener.local_addr()?.port();
        let (pause, mut request) = oneshot::channel();
        let (ack, paused) = oneshot::channel();
        let (resume, release) = oneshot::channel();
        let task = tokio::spawn(async move {
            let (mut client, _) = listener.accept().await?;
            let mut server = TcpStream::connect(("127.0.0.1", upstream)).await?;
            let (mut from_client, mut to_client) = client.split();
            let (mut from_server, mut to_server) = server.split();
            let downstream = async {
                let mut buf = [0; 8192];
                loop {
                    tokio::select! {
                        _=&mut request => break,
                        read=from_server.read(&mut buf) => {
                            let n=read?;
                            if n==0 {return Ok(());}
                            to_client.write_all(&buf[..n]).await?;
                        }
                    }
                }
                let _ = ack.send(());
                if release.await.is_ok() {
                    tokio::io::copy(&mut from_server, &mut to_client).await?;
                }
                Ok(())
            };
            tokio::select! {
                sent=tokio::io::copy(&mut from_client,&mut to_server)=>sent.map(|_|()),
                result=downstream=>result,
            }
        });
        let pool = PgPoolOptions::new()
            .max_connections(1)
            .test_before_acquire(false)
            .acquire_timeout(Duration::from_secs(3))
            .connect_with(options.port(port))
            .await?;
        let pid = sqlx::query_scalar("SELECT pg_backend_pid()")
            .fetch_one(&pool)
            .await?;
        timeout(Duration::from_secs(3), async {
            while pool.num_idle() != 1 {
                tokio::task::yield_now().await;
            }
        })
        .await?;
        Ok(Self {
            pool,
            pid,
            pause,
            paused,
            resume,
            task,
        })
    }
}

#[tokio::test]
async fn missing_commit_reply_is_unknown_and_same_key_recovers_once() -> Result<(), Error> {
    lose_ack(103, false).await
}

#[tokio::test]
async fn lost_ack_after_disconnect_reaches_supervisor() -> Result<(), Error> {
    lose_ack(106, true).await
}

async fn lose_ack(key: i64, disconnect: bool) -> Result<(), Error> {
    let db = connect().await?;
    let held = lock(&db, key).await?;
    let gate = Gate::open().await?;
    let mut commands = Commands::new(gate.pool.clone())?;
    let reply = commands.submit(key, Action::Confirm)?;
    wait_for(&db, COMMIT_BLOCKED, key).await?;
    let reply = if disconnect {
        drop(reply);
        None
    } else {
        Some(reply)
    };
    gate.pause.send(()).unwrap();
    gate.paused.await?;
    held.commit().await?;
    wait_for(
        &db,
        "SELECT EXISTS(SELECT FROM commands WHERE request_key=$1)",
        key,
    )
    .await?;
    let (id, jobs) = row(&db, key).await?;
    assert_eq!(jobs, 1);
    drop(gate.resume);
    gate.task.await??;

    if let Some(reply) = reply {
        assert_eq!(reply.await??, Outcome::CommitUnknown);
        commands.drain().await?;
    } else {
        assert_eq!(
            commands.drain().await.unwrap_err().to_string(),
            "unobserved write outcome"
        );
    }
    gate.pool.close().await;
    let mut retry = Commands::new(db.clone())?;
    let result = retry.submit(key, Action::Confirm)?;
    retry.drain().await?;
    assert_eq!(result.await??, Outcome::Replay(id));
    assert_eq!(row(&db, key).await?, (id, 1));
    db.close().await;
    Ok(())
}

#[tokio::test]
async fn dropping_sqlx_begin_does_not_leak_a_transaction() -> Result<(), Error> {
    let db = connect().await?;
    let gate = Gate::open().await?;
    gate.pause.send(()).unwrap();
    gate.paused.await?;
    let pool = gate.pool.clone();
    let begin = tokio::spawn(async move { pool.begin().await });
    wait_for(
        &db,
        "SELECT EXISTS(SELECT FROM pg_stat_activity WHERE pid::bigint=$1
        AND state='idle in transaction' AND query LIKE 'BEGIN%')",
        i64::from(gate.pid),
    )
    .await?;
    begin.abort();
    assert!(begin.await.unwrap_err().is_cancelled());
    gate.resume.send(()).unwrap();
    let pid: i32 = sqlx::query_scalar("SELECT pg_backend_pid()")
        .fetch_one(&gate.pool)
        .await?;
    assert_eq!(pid, gate.pid);
    wait_for(&db,"SELECT EXISTS(SELECT FROM pg_stat_activity WHERE pid::bigint=$1 AND state='idle' AND xact_start IS NULL)",i64::from(pid)).await?;
    gate.pool.close().await;
    gate.task.await??;
    db.close().await;
    Ok(())
}

#[tokio::test]
async fn cancelled_wait_during_begin_returns_clean_connection() -> Result<(), Error> {
    let db = connect().await?;
    let gate = Gate::open().await?;
    let mut commands = Commands::new(gate.pool.clone())?;
    gate.pause.send(()).unwrap();
    gate.paused.await?;
    let reply = commands.submit(104, Action::Confirm)?;

    wait_for(
        &db,
        "SELECT EXISTS(SELECT FROM pg_stat_activity WHERE pid::bigint=$1
        AND state='idle in transaction' AND query LIKE 'BEGIN%')",
        i64::from(gate.pid),
    )
    .await?;
    drop(reply);
    gate.resume.send(()).unwrap();
    commands.drain().await?;
    let pid: i32 = sqlx::query_scalar("SELECT pg_backend_pid()")
        .fetch_one(&gate.pool)
        .await?;
    assert_eq!(pid, gate.pid);
    wait_for(&db,"SELECT EXISTS(SELECT FROM pg_stat_activity WHERE pid::bigint=$1 AND state='idle' AND xact_start IS NULL)",i64::from(pid)).await?;
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM commands WHERE request_key=104")
            .fetch_one(&db)
            .await?,
        0
    );
    gate.pool.close().await;
    gate.task.await??;
    db.close().await;
    Ok(())
}
