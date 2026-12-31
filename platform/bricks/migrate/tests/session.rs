#![cfg(feature = "integration")]

use futures_util::TryStreamExt;
use migrate::{Check, Error, File, Plan};
use sqlx::{
    Connection, Executor, PgConnection,
    postgres::{PgConnectOptions, PgSslMode},
};
use std::{env, time::Duration};
use tokio::{
    io::{self, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    time::Instant,
};
use tokio_util::codec::LengthDelimitedCodec;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;

fn deadline() -> Instant {
    Instant::now() + Duration::from_secs(5)
}

async fn connect() -> Result<PgConnection> {
    connect_on(env::var("MIGRATE_PORT")?.parse()?).await
}

async fn connect_on(port: u16) -> Result<PgConnection> {
    let password = env::var("MIGRATE_PASSWORD")?;
    if port == 0 || password.is_empty() || env::var_os("PGHOSTADDR").is_some() {
        return Err("expected disposable PostgreSQL on loopback".into());
    }
    let options = PgConnectOptions::new_without_pgpass()
        .host("127.0.0.1")
        .port(port)
        .database("migrate")
        .username("migrate_migrator")
        .password(&password)
        .ssl_mode(PgSslMode::Disable);
    let mut conn = PgConnection::connect_with(&options).await?;
    assert!(
        sqlx::query_scalar::<_, bool>(
            "SELECT current_user = 'migrate_migrator' AND current_database() = 'migrate'
         AND current_schema = 'app' AND NOT rolsuper FROM pg_roles WHERE rolname = current_user"
        )
        .fetch_one(&mut conn)
        .await?
    );
    Ok(conn)
}

async fn reset() -> Result<PgConnection> {
    let mut conn = connect().await?;
    conn.execute(
        "DROP FUNCTION IF EXISTS migrations.interrupt() CASCADE;
         DROP TABLE IF EXISTS app.items, app.pending, app.queue_log,
         migrations.applied_versions, migrations._sqlx_migrations, migrations.saved",
    )
    .await?;
    Ok(conn)
}

const INITIAL: File = File {
    filename: "00001_initial.sql",
    sql: "CREATE TABLE app.items (id bigint PRIMARY KEY, label text)",
};
const POPULATE: File = File {
    filename: "00003_populate.sql",
    sql: "INSERT INTO app.items VALUES (1, 'a'), (2, 'a')",
};
const PENDING: File = File {
    filename: "00004_pending.sql",
    sql: "CREATE TABLE app.pending (id bigint)",
};
const CHECK: Check = Check {
    name: "items.primary_key",
    sql: "SELECT EXISTS (SELECT FROM pg_constraint WHERE conrelid='app.items'::regclass AND contype='p')",
};

#[tokio::test]
async fn exact_prefix_precedes_new_sql_and_postconditions_run_even_on_noop() -> Result<()> {
    let mut observer = reset().await?;
    let plan = Plan::new("migrate", &[INITIAL, POPULATE], &[CHECK])?;
    assert_eq!(plan.run(connect().await?, deadline()).await?, 2);
    assert_eq!(plan.run(connect().await?, deadline()).await?, 0);
    assert!(sqlx::query_scalar::<_, bool>(
        "SELECT count(*) = 2 AND bool_and(success AND
         ((version = 1 AND description = '00001_initial.sql' AND checksum = sha384(convert_to($1,'UTF8')))
          OR (version = 3 AND description = '00003_populate.sql' AND checksum = sha384(convert_to($2,'UTF8')))))
         FROM migrations._sqlx_migrations"
    ).bind(INITIAL.sql).bind(POPULATE.sql).fetch_one(&mut observer).await?);
    let renamed = File {
        filename: "00001_renamed.sql",
        ..INITIAL
    };
    let edited = File {
        sql: "SELECT 1",
        ..INITIAL
    };
    let gap = File {
        filename: "00002_gap.sql",
        ..PENDING
    };
    for files in [
        &[renamed, POPULATE][..],
        &[edited, POPULATE, PENDING],
        &[INITIAL],
        &[INITIAL, gap, POPULATE],
        &[POPULATE, PENDING],
    ] {
        let changed = Plan::new("migrate", files, &[CHECK])?;
        let err = changed.run(connect().await?, deadline()).await.unwrap_err();
        assert_eq!((err.applied, err.reason), (0, Error::History));
    }
    assert!(
        sqlx::query_scalar::<_, bool>("SELECT to_regclass('app.pending') IS NULL")
            .fetch_one(&mut observer)
            .await?
    );
    observer
        .execute("ALTER TABLE app.items DROP CONSTRAINT items_pkey")
        .await?;
    let err = plan.run(connect().await?, deadline()).await.unwrap_err();
    assert_eq!(
        (err.applied, err.reason),
        (0, Error::Postcondition(CHECK.name))
    );
    observer
        .execute("ALTER TABLE app.items ADD PRIMARY KEY(id)")
        .await?;
    assert_eq!(plan.run(connect().await?, deadline()).await?, 0);
    Ok(())
}

#[tokio::test]
async fn damaged_history_stops_before_queue_and_sql_until_operator_restore() -> Result<()> {
    let mut observer = reset().await?;
    let plan = Plan::new("migrate", &[INITIAL, POPULATE, PENDING], &[CHECK])?;
    Plan::new("migrate", &[INITIAL, POPULATE], &[CHECK])?
        .run(connect().await?, deadline())
        .await?;
    observer
        .execute(
            "CREATE TABLE migrations.saved (LIKE migrations._sqlx_migrations INCLUDING ALL);
         INSERT INTO migrations.saved SELECT * FROM migrations._sqlx_migrations;
         DELETE FROM migrations._sqlx_migrations WHERE version=3",
        )
        .await?;
    for (damage, still_damaged) in [
        (
            "SELECT 1",
            "SELECT count(*)=1 FROM migrations._sqlx_migrations",
        ),
        (
            "DROP TABLE migrations._sqlx_migrations",
            "SELECT to_regclass('migrations._sqlx_migrations') IS NULL",
        ),
    ] {
        observer.execute(damage).await?;
        let err = plan
            .run_with_queue(connect().await?, deadline(), async |conn| {
                conn.execute("CREATE TABLE app.queue_log(pid int)").await?;
                Ok(())
            })
            .await
            .unwrap_err();
        assert_eq!((err.applied, err.reason), (0, Error::History));
        assert!(
            sqlx::query_scalar::<_, bool>(still_damaged)
                .fetch_one(&mut observer)
                .await?
        );
        assert!(
            sqlx::query_scalar::<_, bool>(
                "SELECT to_regclass('app.pending') IS NULL AND to_regclass('app.queue_log') IS NULL"
            )
            .fetch_one(&mut observer)
            .await?
        );
    }
    observer
        .execute("ALTER TABLE migrations.saved RENAME TO _sqlx_migrations")
        .await?;
    assert_eq!(plan.run(connect().await?, deadline()).await?, 1);
    Ok(())
}

#[tokio::test]
async fn a_checksum_without_an_ordered_version_blocks_a_noop_release() -> Result<()> {
    let mut observer = reset().await?;
    let plan = Plan::new("migrate", &[INITIAL], &[CHECK])?;
    assert_eq!(plan.run(connect().await?, deadline()).await?, 1);
    observer
        .execute("DELETE FROM migrations.applied_versions WHERE version = 1")
        .await?;
    let err = plan.run(connect().await?, deadline()).await.unwrap_err();
    assert_eq!((err.applied, err.reason), (0, Error::History));
    observer
        .execute("INSERT INTO migrations.applied_versions (version) VALUES (1)")
        .await?;
    assert_eq!(plan.run(connect().await?, deadline()).await?, 0);
    Ok(())
}

#[tokio::test]
async fn cleared_or_missing_journals_are_not_a_fresh_install() -> Result<()> {
    let mut observer = reset().await?;
    let plan = Plan::new("migrate", &[INITIAL], &[CHECK])?;
    plan.run(connect().await?, deadline()).await?;
    for damage in [
        "TRUNCATE migrations.applied_versions, migrations._sqlx_migrations",
        "DROP TABLE migrations.applied_versions, migrations._sqlx_migrations",
    ] {
        observer.execute(damage).await?;
        let err = plan.run(connect().await?, deadline()).await.unwrap_err();
        assert_eq!((err.applied, err.reason), (0, Error::History));
    }
    assert!(
        sqlx::query_scalar::<_, bool>(
            "SELECT to_regclass('migrations._sqlx_migrations') IS NULL
            AND to_regclass('migrations.applied_versions') IS NULL"
        )
        .fetch_one(&mut observer)
        .await?
    );
    Ok(())
}

#[tokio::test]
async fn reject_wrong_target_or_expired_admission_before_ledger_creation() -> Result<()> {
    let mut observer = reset().await?;
    let other = Plan::new("other", &[INITIAL], &[CHECK])?;
    let err = other.run(connect().await?, deadline()).await.unwrap_err();
    assert_eq!(err.reason, Error::Session);
    let plan = Plan::new("migrate", &[INITIAL], &[CHECK])?;
    let mut wrong = connect().await?;
    wrong.execute("SET search_path = public").await?;
    let err = plan.run(wrong, deadline()).await.unwrap_err();
    assert_eq!(err.reason, Error::Session);
    let err = plan
        .run(connect().await?, Instant::now())
        .await
        .unwrap_err();
    assert_eq!(err.reason, Error::Deadline);
    assert!(sqlx::query_scalar::<_, bool>(
        "SELECT to_regclass('migrations._sqlx_migrations') IS NULL AND to_regclass('app.items') IS NULL"
    ).fetch_one(&mut observer).await?);
    Ok(())
}

struct RelayedSession {
    owner: PgConnection,
    pid: i32,
    client: TcpStream,
    server: TcpStream,
}

async fn relayed_session() -> Result<RelayedSession> {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
    let port = listener.local_addr()?.port();
    let mut handshake = std::pin::pin!(async {
        let mut owner = connect_on(port).await?;
        let pid: i32 = sqlx::query_scalar("SELECT pg_backend_pid()")
            .fetch_one(&mut owner)
            .await?;
        Result::Ok((owner, pid))
    });
    let (mut client, _) = tokio::select! {
        accepted = listener.accept() => accepted?,
        result = &mut handshake => {
            result?;
            panic!("session opened before relay accepted the connection");
        }
    };
    let db_port = env::var("MIGRATE_PORT")?.parse::<u16>()?;
    let mut server = TcpStream::connect(("127.0.0.1", db_port)).await?;
    let (owner, pid) = tokio::select! {
        result = &mut handshake => result?,
        result = io::copy_bidirectional(&mut client, &mut server) => panic!("relay closed during startup: {result:?}"),
    };
    Ok(RelayedSession {
        owner,
        pid,
        client,
        server,
    })
}

async fn expire_before_commit(
    observer: &mut PgConnection,
    plan: &Plan,
    statement: &str,
) -> Result<()> {
    let RelayedSession {
        owner,
        pid,
        mut client,
        mut server,
    } = tokio::time::timeout_at(deadline(), relayed_session()).await??;
    let (mut requests, mut replies) = client.split();
    let (from_db, mut to_db) = server.split();
    let mut messages = LengthDelimitedCodec::builder()
        .length_field_offset(1)
        .length_adjustment(1)
        .num_skip(0)
        .new_read(from_db);
    let mut forward = std::pin::pin!(async {
        io::copy(&mut requests, &mut to_db).await?;
        to_db.shutdown().await
    });
    let until = deadline();
    let mut run = std::pin::pin!(plan.run(owner, until));
    tokio::time::timeout_at(until, async {
        let mut response = Vec::new();
        let mut command_complete = false;
        loop {
            let message = tokio::select! {
                result = &mut run => panic!("missed {statement} before commit: {result:?}"),
                result = &mut forward => panic!("client closed: {result:?}"),
                result = messages.try_next() => result?.expect("server closed before commit"),
            };
            response.extend_from_slice(&message);
            command_complete |= message[0] == b'C';
            if message[0] != b'Z' {
                continue;
            }
            replies.write_all(&response).await?;
            response.clear();
            let executed = std::mem::take(&mut command_complete);
            if !executed || message.last() != Some(&b'T') {
                continue;
            }
            if sqlx::query_scalar::<_, bool>(
                "SELECT EXISTS (SELECT FROM pg_stat_activity
                 WHERE pid = $1 AND state = 'idle in transaction'
                   AND query LIKE $2)",
            )
            .bind(pid)
            .bind(statement)
            .fetch_one(&mut *observer)
            .await?
            {
                return Ok::<_, sqlx::Error>(());
            }
        }
    })
    .await??;
    tokio::time::pause();
    tokio::time::advance(Duration::from_secs(6)).await;
    tokio::time::resume();
    let err = run.await.unwrap_err();
    assert_eq!((err.applied, err.reason), (0, Error::Deadline));
    tokio::time::timeout_at(deadline(), &mut forward).await??;
    tokio::time::timeout_at(
        deadline(),
        sqlx::query("SELECT pg_advisory_xact_lock(4097083626)").execute(observer),
    )
    .await??;
    Ok(())
}

#[tokio::test]
async fn expiry_before_commit_keeps_ledger_creation_and_service_sql_uncommitted() -> Result<()> {
    let mut observer = reset().await?;
    let plan = Plan::new("migrate", &[INITIAL], &[CHECK])?;
    expire_before_commit(
        &mut observer,
        &plan,
        "CREATE TABLE migrations.applied_versions%",
    )
    .await?;
    assert!(
        sqlx::query_scalar::<_, bool>(
            "SELECT to_regclass('migrations.applied_versions') IS NULL
            AND to_regclass('migrations._sqlx_migrations') IS NULL"
        )
        .fetch_one(&mut observer)
        .await?
    );
    expire_before_commit(&mut observer, &plan, "%pg_catalog.pg_locks%").await?;
    assert_eq!(plan.run(connect().await?, deadline()).await?, 1);
    Ok(())
}

#[tokio::test]
async fn killed_queue_session_cannot_continue_and_a_fresh_plan_takes_the_lock() -> Result<()> {
    let mut observer = reset().await?;
    let contender = connect().await?;
    let file = File {
        filename: "00001_initial.sql",
        sql: "CREATE TABLE app.items AS SELECT pg_backend_pid() AS pid",
    };
    let check = Check {
        name: "items.session",
        sql: "SELECT pid = pg_backend_pid() AND EXISTS (
                SELECT FROM app.queue_log WHERE pid = pg_backend_pid()
              ) AND EXISTS (
                SELECT FROM pg_locks WHERE locktype = 'advisory' AND pid = pg_backend_pid()
                  AND objid = 4097083626 AND granted
              ) FROM app.items",
    };
    let plan = Plan::new("migrate", &[file], &[check])?;
    let failed = plan
        .run_with_queue(connect().await?, deadline(), async |conn| {
            conn.execute(
                "CREATE TABLE app.queue_log AS SELECT pg_backend_pid() AS pid
             FROM migrations.applied_versions WHERE version = 0",
            )
            .await?;
            let pid: i32 = sqlx::query_scalar(
                "SELECT pid FROM app.queue_log JOIN pg_locks USING (pid)
             WHERE locktype = 'advisory' AND objid = 4097083626 AND granted",
            )
            .fetch_one(&mut observer)
            .await?;
            let wait_until = Instant::now() + Duration::from_millis(100);
            assert_eq!(
                plan.run(contender, wait_until).await.unwrap_err().reason,
                Error::Deadline
            );
            assert!(
                sqlx::query_scalar::<_, bool>("SELECT pg_terminate_backend($1, 1000)")
                    .bind(pid)
                    .fetch_one(&mut observer)
                    .await?
            );
            Ok(())
        })
        .await
        .unwrap_err();
    assert_eq!((failed.applied, failed.reason), (0, Error::Session));
    assert!(sqlx::query_scalar::<_, bool>(
        "SELECT to_regclass('app.items') IS NULL AND NOT EXISTS (SELECT FROM migrations._sqlx_migrations)
         AND (SELECT count(*) = 1 FROM app.queue_log)"
    ).fetch_one(&mut observer).await?);
    let mut replacement = connect().await?;
    let failed = plan
        .run_with_queue(connect().await?, deadline(), async |conn| {
            std::mem::swap(conn, &mut replacement);
            Ok(())
        })
        .await
        .unwrap_err();
    assert_eq!((failed.applied, failed.reason), (0, Error::Session));
    replacement.close().await?;
    let count = plan
        .run_with_queue(connect().await?, deadline(), async |conn| {
            conn.execute("INSERT INTO app.queue_log VALUES (pg_backend_pid())")
                .await?;
            Ok(())
        })
        .await?;
    assert_eq!(count, 1);
    Ok(())
}

async fn interrupt_checksum(conn: &mut PgConnection) -> sqlx::Result<()> {
    conn.execute(
        "CREATE FUNCTION migrations.interrupt() RETURNS trigger LANGUAGE plpgsql AS $$
            BEGIN
                PERFORM pg_terminate_backend(pg_backend_pid());
                RETURN NEW;
            END
         $$;
         CREATE TRIGGER interrupt AFTER INSERT ON migrations._sqlx_migrations
            FOR EACH ROW WHEN (NEW.version = 3) EXECUTE FUNCTION migrations.interrupt()",
    )
    .await?;
    Ok(())
}

#[tokio::test]
async fn killing_the_ledger_writer_rolls_back_only_the_uncommitted_file() -> Result<()> {
    let mut observer = reset().await?;
    let update = File {
        sql: "-- no-transaction mode is unnecessary here\nINSERT INTO app.items VALUES (1, 'a')",
        ..POPULATE
    };
    let plan = Plan::new("migrate", &[INITIAL, update, PENDING], &[CHECK])?;
    let failed = plan
        .run_with_queue(connect().await?, deadline(), interrupt_checksum)
        .await
        .unwrap_err();
    assert_eq!((failed.applied, failed.reason), (1, Error::Session));
    assert!(
        sqlx::query_scalar::<_, bool>(
            "SELECT (SELECT array_agg(version ORDER BY position) FROM migrations.applied_versions)
                = ARRAY[0,1]::bigint[]
         AND (SELECT array_agg(version) FROM migrations._sqlx_migrations) = ARRAY[1]::bigint[]
         AND NOT EXISTS (SELECT FROM app.items) AND to_regclass('app.pending') IS NULL"
        )
        .fetch_one(&mut observer)
        .await?
    );
    observer
        .execute("DROP FUNCTION migrations.interrupt() CASCADE")
        .await?;
    assert_eq!(plan.run(connect().await?, deadline()).await?, 2);
    assert_eq!(plan.run(connect().await?, deadline()).await?, 0);
    Ok(())
}

#[tokio::test]
async fn concurrent_index_survives_interrupted_history_and_reconciles_on_safe_rerun() -> Result<()>
{
    let mut observer = reset().await?;
    let index = File {
        filename: "00003_lookup.sql",
        sql: "-- no-transaction\nCREATE INDEX CONCURRENTLY IF NOT EXISTS lookup ON app.items(label)",
    };
    let check = Check {
        name: "items.lookup",
        sql: "SELECT indisvalid AND indisready AND indrelid = 'app.items'::regclass
              AND indnkeyatts = 1 AND pg_get_indexdef(indexrelid, 1, false) = 'label'
              FROM pg_index WHERE indexrelid = 'app.lookup'::regclass",
    };
    let plan = Plan::new("migrate", &[INITIAL, index], &[check])?;
    let err = plan
        .run_with_queue(connect().await?, deadline(), interrupt_checksum)
        .await
        .unwrap_err();
    assert_eq!((err.applied, err.reason), (1, Error::Session));
    assert!(
        sqlx::query_scalar::<_, bool>(check.sql)
            .fetch_one(&mut observer)
            .await?
    );
    assert!(
        sqlx::query_scalar::<_, bool>(
            "SELECT NOT EXISTS (SELECT FROM migrations.applied_versions WHERE version = 3)
            AND NOT EXISTS (SELECT FROM migrations._sqlx_migrations WHERE version = 3)"
        )
        .fetch_one(&mut observer)
        .await?
    );
    observer
        .execute("DROP FUNCTION migrations.interrupt() CASCADE")
        .await?;
    let lost = Check {
        name: "after_commit",
        sql: "SELECT pg_terminate_backend(pg_backend_pid())",
    };
    let err = Plan::new("migrate", &[INITIAL, index], &[check, lost])?
        .run(connect().await?, deadline())
        .await
        .unwrap_err();
    assert_eq!((err.applied, err.reason), (1, Error::Session));
    assert!(
        sqlx::query_scalar::<_, bool>(
            "SELECT description = '00003_lookup.sql' AND checksum = sha384(convert_to($1,'UTF8'))
           AND success AND versions.xmin = ledger.xmin
         FROM migrations.applied_versions versions
         JOIN migrations._sqlx_migrations ledger USING (version)
         WHERE version = 3"
        )
        .bind(index.sql)
        .fetch_one(&mut observer)
        .await?
    );
    assert_eq!(plan.run(connect().await?, deadline()).await?, 0);
    observer
        .execute("DELETE FROM migrations._sqlx_migrations WHERE version = 3")
        .await?;
    let err = plan.run(connect().await?, deadline()).await.unwrap_err();
    assert_eq!((err.applied, err.reason), (0, Error::History));
    Ok(())
}

#[tokio::test]
async fn journal_read_revoked_during_migration_fails_after_commit() -> Result<()> {
    let mut observer = reset().await?;
    let revoke = File {
        filename: "00002_revoke.sql",
        sql: "REVOKE SELECT ON migrations.applied_versions FROM CURRENT_USER",
    };
    let plan = Plan::new("migrate", &[INITIAL, revoke], &[CHECK])?;
    let err = plan.run(connect().await?, deadline()).await.unwrap_err();
    assert_eq!((err.applied, err.reason), (2, Error::History));
    observer
        .execute("GRANT SELECT ON migrations.applied_versions TO CURRENT_USER")
        .await?;
    assert_eq!(plan.run(connect().await?, deadline()).await?, 0);
    Ok(())
}

#[tokio::test]
async fn release_reports_the_first_failing_check_in_plan_order_on_every_run() -> Result<()> {
    reset().await?.close().await?;
    let first = Check {
        name: "items.z",
        sql: "SELECT false",
    };
    let second = Check {
        name: "items.a",
        sql: "SELECT false",
    };
    let plan = Plan::new("migrate", &[INITIAL], &[CHECK, first, second])?;
    assert_eq!(
        plan.check_names().collect::<Vec<_>>(),
        ["app_indexes", "items.primary_key", "items.z", "items.a"]
    );
    for applied in [1, 0] {
        let err = plan.run(connect().await?, deadline()).await.unwrap_err();
        assert_eq!(
            (err.applied, err.reason),
            (applied, Error::Postcondition("items.z"))
        );
    }
    Ok(())
}

#[tokio::test]
async fn checks_require_one_read_only_true_and_redact_errors_on_failure() -> Result<()> {
    let mut observer = reset().await?;
    for (index, sql) in [
        "SELECT false",
        "SELECT true WHERE false",
        "SELECT true, true",
        "SELECT true UNION ALL SELECT true",
        "SELECT 'true'::text",
        "SELECT NULL::boolean",
        "SELECT true; SELECT false",
        "SELECT 1 / i = 1 FROM (VALUES (1), (0)) AS input(i)",
        "INSERT INTO app.items (id) VALUES (9) RETURNING true",
        "SELECT true FROM app.secret_canary",
    ]
    .into_iter()
    .enumerate()
    {
        let check = Check {
            name: "items.check",
            sql,
        };
        let plan = Plan::new("migrate", &[INITIAL], &[check])?;
        let err = plan.run(connect().await?, deadline()).await.unwrap_err();
        assert_eq!(err.applied, usize::from(index == 0));
        assert_eq!(err.reason, Error::Postcondition(check.name));
        assert!(!format!("{err:?} {err}").contains("secret_canary"));
        assert!(std::error::Error::source(&err).is_none());
    }
    assert!(
        sqlx::query_scalar::<_, bool>("SELECT NOT EXISTS (SELECT FROM app.items)")
            .fetch_one(&mut observer)
            .await?
    );
    Ok(())
}

#[tokio::test]
async fn invalid_index_stops_the_plan_until_repaired() -> Result<()> {
    let mut observer = reset().await?;
    let index = File {
        filename: "00004_unique_label.sql",
        sql: "-- no-transaction\nCREATE UNIQUE INDEX CONCURRENTLY IF NOT EXISTS unique_label ON app.items(label)",
    };
    let plan = Plan::new("migrate", &[INITIAL, POPULATE, index], &[CHECK])?;
    let err = plan.run(connect().await?, deadline()).await.unwrap_err();
    assert_eq!((err.applied, err.reason), (2, Error::Apply(4)));
    assert!(
        sqlx::query_scalar::<_, bool>(
            "SELECT NOT indisvalid FROM pg_index WHERE indexrelid = 'app.unique_label'::regclass"
        )
        .fetch_one(&mut observer)
        .await?
    );
    let err = plan.run(connect().await?, deadline()).await.unwrap_err();
    assert_eq!(
        (err.applied, err.reason),
        (0, Error::Postcondition("app_indexes"))
    );
    observer
        .execute("DROP INDEX CONCURRENTLY app.unique_label")
        .await?;
    let failing_check = Check {
        name: "items.after_indexes",
        sql: "SELECT false",
    };
    let applied = Plan::new("migrate", &[INITIAL, POPULATE], &[failing_check])?;
    let err = applied
        .run_with_queue(connect().await?, deadline(), async |conn| {
            let err = conn.execute(index.sql).await.unwrap_err();
            assert_eq!(
                err.as_database_error().unwrap().code().as_deref(),
                Some("23505")
            );
            Ok(())
        })
        .await
        .unwrap_err();
    assert_eq!(
        (err.applied, err.reason),
        (0, Error::Postcondition("app_indexes"))
    );
    observer
        .execute("DROP INDEX CONCURRENTLY app.unique_label")
        .await?;
    observer
        .execute("DELETE FROM app.items WHERE id = 2")
        .await?;
    assert_eq!(plan.run(connect().await?, deadline()).await?, 1);
    assert!(sqlx::query_scalar::<_, bool>(
        "SELECT indisvalid AND indisunique FROM pg_index WHERE indexrelid = 'app.unique_label'::regclass"
    ).fetch_one(&mut observer).await?);
    Ok(())
}

#[tokio::test]
async fn dropping_a_plan_during_queue_work_discards_the_session() -> Result<()> {
    let mut observer = reset().await?;
    let owner = connect().await?;
    let plan = Plan::new("migrate", &[INITIAL], &[CHECK])?;
    let task = tokio::spawn(async move {
        plan.run_with_queue(owner, deadline(), async |conn| {
            sqlx::query("CREATE TABLE app.queue_log AS SELECT pg_backend_pid() AS pid")
                .execute(conn)
                .await?;
            std::future::pending().await
        })
        .await
    });
    tokio::time::timeout_at(deadline(), async {
        while !sqlx::query_scalar::<_, bool>("SELECT to_regclass('app.queue_log') IS NOT NULL")
            .fetch_one(&mut observer)
            .await?
        {
            tokio::task::yield_now().await;
        }
        Ok::<_, sqlx::Error>(())
    })
    .await??;
    task.abort();
    assert!(task.await.unwrap_err().is_cancelled());
    let fresh = Plan::new("migrate", &[INITIAL], &[CHECK])?;
    assert_eq!(fresh.run(connect().await?, deadline()).await?, 1);
    assert!(
        sqlx::query_scalar::<_, bool>(
            "SELECT NOT EXISTS (SELECT FROM pg_stat_activity JOIN app.queue_log USING (pid))"
        )
        .fetch_one(&mut observer)
        .await?
    );
    Ok(())
}

#[tokio::test]
async fn a_noop_release_requires_confirmation_of_the_final_unlock() -> Result<()> {
    reset().await?.close().await?;
    let plan = Plan::new("migrate", &[INITIAL], &[CHECK])?;
    assert_eq!(plan.run(connect().await?, deadline()).await?, 1);
    let unlock = Check {
        name: "release.unlock",
        sql: "SELECT pg_advisory_unlock(4097083626)",
    };
    let err = Plan::new("migrate", &[INITIAL], &[CHECK, unlock])?
        .run(connect().await?, deadline())
        .await
        .unwrap_err();
    assert_eq!((err.applied, err.reason), (0, Error::Session));
    assert_eq!(plan.run(connect().await?, deadline()).await?, 0);
    Ok(())
}

#[tokio::test]
async fn queue_or_file_failure_cannot_advance_history() -> Result<()> {
    let mut observer = reset().await?;
    let invalid = File {
        sql: "CREATE TABLE app.items(id int); SELECT 1/0",
        ..INITIAL
    };
    let plan = Plan::new("migrate", &[invalid], &[])?;
    let err = plan
        .run_with_queue(connect().await?, deadline(), async |conn| {
            conn.execute("SELECT 1 FROM app.private_canary").await?;
            Ok(())
        })
        .await
        .unwrap_err();
    assert_eq!((err.applied, err.reason), (0, Error::Queue));
    assert!(!format!("{err:?} {err}").contains("private_canary"));
    let err = plan.run(connect().await?, deadline()).await.unwrap_err();
    assert_eq!((err.applied, err.reason), (0, Error::Apply(1)));
    let unlock = File {
        sql: "CREATE TABLE app.items(id int); SELECT pg_advisory_unlock_all(); SELECT pg_advisory_lock_shared(4097083626)",
        ..INITIAL
    };
    let err = Plan::new("migrate", &[unlock], &[])?
        .run(connect().await?, deadline())
        .await
        .unwrap_err();
    assert_eq!((err.applied, err.reason), (0, Error::Session));
    assert!(sqlx::query_scalar::<_, bool>(
        "SELECT to_regclass('app.items') IS NULL AND NOT EXISTS (SELECT FROM migrations._sqlx_migrations)
         AND NOT EXISTS (SELECT FROM migrations.applied_versions WHERE version > 0)"
    ).fetch_one(&mut observer).await?);
    Ok(())
}
