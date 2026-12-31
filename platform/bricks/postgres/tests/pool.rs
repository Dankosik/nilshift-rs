#![cfg(feature = "integration")]

use postgres::{
    Access, Config, Error, Purpose, WriteTimeouts, check_access, checkout, close, release,
};
use sqlx::{
    ConnectOptions, Connection, Executor, PgConnection, PgPool,
    postgres::{PgConnectOptions, PgPoolOptions, PgSslMode},
};
use std::{env, path::PathBuf, time::Duration};
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

fn files() -> PathBuf {
    env::var_os("POOL_FILES")
        .expect("use just test-storage")
        .into()
}

fn config(user: &str) -> Config<'_> {
    let port = env::var("POOL_PORT").expect("use just test-storage");
    Config {
        address: format!("127.0.0.1:{port}").parse().unwrap(),
        database: "ledger",
        user,
        password: config::read_secret(&files().join(user), "password").unwrap(),
        roots: tls::load_roots(&files().join("ca.pem"), "ca").unwrap(),
        timeouts: Default::default(),
    }
}

fn deadline() -> Instant {
    Instant::now() + Duration::from_secs(5)
}

fn options(user: &str) -> PgConnectOptions {
    let cfg = config(user);
    PgConnectOptions::new_without_pgpass()
        .host("127.0.0.1")
        .port(cfg.address.port())
        .database("ledger")
        .username(cfg.user)
        .password(cfg.password.expose())
        .ssl_mode(PgSslMode::VerifyFull)
        .ssl_root_cert_from_pem(cfg.roots.into_pem())
}

async fn direct(user: &str) -> PgConnection {
    options(user).connect().await.unwrap()
}

async fn open(user: &str, purpose: Purpose) -> Result<PgPool, Error> {
    config(user)
        .open_pool("ledger", purpose, 1, deadline(), &CancellationToken::new())
        .await
}

async fn migration() -> Result<PgConnection, Error> {
    config("ledger_migrator")
        .connect_migrator("ledger", deadline(), &CancellationToken::new())
        .await
}

#[tokio::test]
async fn trust_and_login_failures_are_distinct_and_redacted() {
    let mut untrusted = config("ledger_app");
    untrusted.roots = tls::load_roots(&files().join("unrelated.pem"), "ca").unwrap();
    let token = CancellationToken::new();
    let failure = untrusted
        .open_pool("ledger", Purpose::Application, 1, deadline(), &token)
        .await
        .unwrap_err();
    assert_eq!(failure, Error::Trust);
    assert_eq!(failure.to_string(), "postgres_trust_failed");
    let mut wrong = config("ledger_migrator");
    wrong.password = config("ledger_app").password;
    let failure = wrong
        .connect_migrator("ledger", deadline(), &token)
        .await
        .unwrap_err();
    assert_eq!(failure, Error::Authentication);
    assert_eq!(failure.to_string(), "postgres_authentication_failed");
    assert!(std::error::Error::source(&failure).is_none());
}

#[tokio::test]
async fn owner_role_limits_and_address_are_checked_before_connecting() {
    let token = CancellationToken::new();
    for (field, cfg, max_connections) in [
        ("user", config("ledger_worker"), 1),
        (
            "database",
            Config {
                database: "another",
                ..config("ledger_app")
            },
            1,
        ),
        (
            "address",
            Config {
                address: "192.0.2.1:5432".parse().unwrap(),
                ..config("ledger_app")
            },
            1,
        ),
        ("max_connections", config("ledger_app"), 0),
        ("max_connections", config("ledger_app"), 1 << 18),
        (
            "statement_ms",
            Config {
                timeouts: postgres::Timeouts {
                    statement_ms: 300_001,
                    ..Default::default()
                },
                ..config("ledger_app")
            },
            1,
        ),
    ] {
        let error = cfg
            .open_pool(
                "ledger",
                Purpose::Application,
                max_connections,
                deadline(),
                &token,
            )
            .await
            .unwrap_err();
        assert_eq!(error, Error::Config(field));
        assert_eq!(
            error.to_string(),
            format!("configuration_invalid component=postgres field={field}")
        );
    }
    assert!(matches!(
        config("ledger_app")
            .open_pool("ledger_app", Purpose::Application, 1, deadline(), &token)
            .await,
        Err(Error::Config("owner"))
    ));
}

#[tokio::test]
async fn migration_preserves_server_idle_timeout_and_rejects_schema_drift() {
    let mut admin = direct("postgres").await;
    admin
        .execute("ALTER ROLE ledger_migrator SET idle_in_transaction_session_timeout = '44s'")
        .await
        .unwrap();
    let connected = migration().await;
    admin
        .execute("ALTER ROLE ledger_migrator RESET idle_in_transaction_session_timeout")
        .await
        .unwrap();
    let mut conn = connected.unwrap();
    let settings: (String, String, String, String) = sqlx::query_as(
        "SELECT current_user::text, current_setting('lock_timeout'), current_setting('statement_timeout'),
            current_setting('idle_in_transaction_session_timeout')"
    ).fetch_one(&mut conn).await.unwrap();
    assert_eq!(
        settings,
        (
            "ledger_migrator".into(),
            "25ms".into(),
            "5s".into(),
            "44s".into()
        )
    );
    conn.close().await.unwrap();
    admin
        .execute("REVOKE CREATE ON SCHEMA migrations FROM ledger_migrator")
        .await
        .unwrap();
    let revoked = migration().await;
    admin
        .execute("GRANT CREATE ON SCHEMA migrations TO ledger_migrator")
        .await
        .unwrap();
    assert_eq!(revoked.unwrap_err(), Error::Target);
    admin
        .execute("ALTER ROLE ledger_webhook IN DATABASE ledger SET search_path = app, public")
        .await
        .unwrap();
    let drifted = open("ledger_webhook", Purpose::Webhook).await;
    admin
        .execute("ALTER ROLE ledger_webhook IN DATABASE ledger SET search_path = app, pg_temp")
        .await
        .unwrap();
    assert_eq!(drifted.unwrap_err(), Error::Target);
    let restored = open("ledger_webhook", Purpose::Webhook).await.unwrap();
    close(&restored, deadline()).await.unwrap();
}

#[tokio::test]
async fn migration_applies_an_explicit_idle_timeout_and_rejects_an_excessive_one() {
    let cancel = CancellationToken::new();
    let mut cfg = config("ledger_migrator");
    cfg.timeouts.idle_in_transaction_ms = 300_000;
    let mut conn = cfg
        .connect_migrator("ledger", deadline(), &cancel)
        .await
        .unwrap();
    let idle_ms: i32 = sqlx::query_scalar(
        "SELECT setting::int FROM pg_settings WHERE name = 'idle_in_transaction_session_timeout'",
    )
    .fetch_one(&mut conn)
    .await
    .unwrap();
    assert_eq!(idle_ms, 300_000);
    conn.close().await.unwrap();

    let mut cfg = config("ledger_migrator");
    cfg.timeouts.idle_in_transaction_ms = 300_001;
    assert_eq!(
        cfg.connect_migrator("ledger", deadline(), &cancel)
            .await
            .unwrap_err(),
        Error::Config("idle_in_transaction_ms")
    );
}

#[tokio::test]
async fn pool_is_exercised_before_handoff() {
    let cancel = CancellationToken::new();
    let pool = config("ledger_app")
        .open_pool("ledger", Purpose::Application, 1, deadline(), &cancel)
        .await
        .unwrap();
    assert_eq!(pool.num_idle(), 1);
    let profile: (String, String, String, String, bool) = sqlx::query_as(
        "SELECT system_user, current_setting('lock_timeout'), current_setting('statement_timeout'),
            current_setting('idle_in_transaction_session_timeout'), ssl
         FROM pg_stat_ssl WHERE pid = pg_backend_pid()",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        profile,
        (
            "scram-sha-256:ledger_app".into(),
            "75ms".into(),
            "250ms".into(),
            "2s".into(),
            true
        )
    );
    pool.close().await;
}

#[tokio::test]
async fn cancellation_in_a_successful_checkout_prevents_handoff() {
    let token = CancellationToken::new();
    let cancel = token.clone();
    let pool = PgPoolOptions::new()
        .max_connections(1)
        .before_acquire(move |_, _| {
            cancel.cancel();
            Box::pin(async { Ok(true) })
        })
        .connect_with(options("ledger_app"))
        .await
        .unwrap();
    assert!(!token.is_cancelled());
    assert_eq!(
        checkout(&pool, deadline(), &token).await.unwrap_err(),
        Error::Cancelled
    );
    assert!(token.is_cancelled());
    assert_eq!(pool.size(), 0);
    let next = CancellationToken::new();
    let conn = checkout(&pool, deadline(), &next).await.unwrap();
    release(conn, deadline(), &next).await.unwrap();
    close(&pool, deadline()).await.unwrap();
}

#[tokio::test]
async fn access_checks_share_one_transaction_and_leave_the_session_clean() {
    let pool = open("ledger_app", Purpose::Application).await.unwrap();
    let token = CancellationToken::new();
    let predicate = sqlx::query_scalar(
        "SELECT current_setting('transaction_isolation') = 'repeatable read'
            AND transaction_timestamp() < statement_timestamp()
            AND set_config('lock_timeout', $1, false) = $1",
    )
    .bind("123ms");
    check_access(&pool, Access::Write, predicate, deadline(), &token)
        .await
        .unwrap();
    let lock: String = sqlx::query_scalar("SHOW lock_timeout")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(lock, "75ms");
    pool.close().await;
}

#[tokio::test]
async fn refused_nested_write_preserves_the_outer_commit() {
    let mut observer = direct("postgres").await;
    observer
        .execute(
            "CREATE TABLE app.outer_write(id int); GRANT INSERT ON app.outer_write TO ledger_app",
        )
        .await
        .unwrap();
    let pool = open("ledger_app", Purpose::Application).await.unwrap();
    let token = CancellationToken::new();
    let mut conn = checkout(&pool, deadline(), &token).await.unwrap();
    let write = WriteTimeouts::default();
    let mut outer = write.begin(&mut conn, deadline(), &token).await.unwrap();
    outer
        .execute("INSERT INTO app.outer_write VALUES (42)")
        .await
        .unwrap();
    let refused = write
        .begin(&mut outer, deadline(), &token)
        .await
        .unwrap_err();
    outer.commit().await.unwrap();
    release(conn, deadline(), &token).await.unwrap();
    let rows = sqlx::query_scalar::<_, i32>("SELECT id FROM app.outer_write")
        .fetch_all(&mut observer)
        .await
        .unwrap();
    observer
        .execute("DROP TABLE app.outer_write")
        .await
        .unwrap();
    pool.close().await;
    assert_eq!(rows, [42]);
    assert_eq!(refused, Error::AlreadyInTransaction);
}

#[tokio::test]
async fn cancellation_at_capacity_and_begin_releases_the_single_slot() {
    let active = CancellationToken::new();
    let cancel = CancellationToken::new();
    let pool = config("ledger_app")
        .open_pool("ledger", Purpose::Application, 1, deadline(), &active)
        .await
        .unwrap();
    let mut held = checkout(&pool, deadline(), &active).await.unwrap();
    let mut blocked = std::pin::pin!(checkout(&pool, deadline(), &cancel));
    tokio::select! {
        biased;
        _ = &mut blocked => panic!("a second checkout exceeded capacity"),
        () = std::future::ready(()) => (),
    }
    cancel.cancel();
    assert!(matches!(blocked.await, Err(Error::Cancelled)));
    assert!(matches!(
        checkout(&pool, Instant::now() + Duration::from_millis(10), &active).await,
        Err(Error::Deadline)
    ));
    assert!(matches!(
        checkout(&pool, deadline(), &active).await,
        Err(Error::AcquireTimeout)
    ));
    let write = WriteTimeouts::default();
    assert!(matches!(
        write.begin(&mut held, deadline(), &cancel).await,
        Err(Error::Cancelled)
    ));
    release(held, deadline(), &active).await.unwrap();
    assert_eq!(pool.num_idle(), 1);
    let mut conn = checkout(&pool, deadline(), &active).await.unwrap();
    let mut tx = write.begin(&mut conn, deadline(), &active).await.unwrap();
    let limits: (String, String, String) = sqlx::query_as(
        "SELECT current_setting('lock_timeout'), current_setting('statement_timeout'), current_setting('transaction_isolation')"
    ).fetch_one(&mut *tx).await.unwrap();
    assert_eq!(
        limits,
        ("650ms".into(), "750ms".into(), "read committed".into())
    );
    drop(tx);
    release(conn, deadline(), &active).await.unwrap();
    let mut conn = checkout(&pool, deadline(), &active).await.unwrap();
    let lock: String = sqlx::query_scalar("SHOW lock_timeout")
        .fetch_one(&mut *conn)
        .await
        .unwrap();
    assert_eq!(lock, "75ms");
    assert_eq!(
        release(conn, deadline(), &cancel).await,
        Err(Error::Cancelled)
    );
    assert_eq!(pool.size(), 0);
    let recovered = checkout(&pool, deadline(), &active).await.unwrap();
    release(recovered, deadline(), &active).await.unwrap();
    pool.close().await;
}

#[tokio::test]
async fn cancel_after_postgres_starts_the_transaction_then_reuse_the_backend() {
    let mut admin = direct("postgres").await;
    let pool = open("ledger_app", Purpose::Application).await.unwrap();
    let active = CancellationToken::new();
    let mut conn = checkout(&pool, deadline(), &active).await.unwrap();
    let pid: i32 = sqlx::query_scalar("SELECT pg_backend_pid()")
        .fetch_one(&mut *conn)
        .await
        .unwrap();
    let cancel = CancellationToken::new();
    {
        let mut begin =
            std::pin::pin!(WriteTimeouts::default().begin(&mut conn, deadline(), &cancel));
        tokio::select! {
            biased;
            _ = &mut begin => panic!("expected a BEGIN round trip"),
            () = std::future::ready(()) => (),
        }
        tokio::time::timeout_at(deadline(), async {
            loop {
                let begun: bool = sqlx::query_scalar(
                    "SELECT xact_start IS NOT NULL FROM pg_stat_activity WHERE pid = $1",
                )
                .bind(pid)
                .fetch_one(&mut admin)
                .await
                .unwrap();
                if begun {
                    break;
                }
            }
        })
        .await
        .unwrap();
        cancel.cancel();
        assert!(matches!(begin.await, Err(Error::Cancelled)));
    }
    release(conn, deadline(), &active).await.unwrap();
    let mut next = checkout(&pool, deadline(), &active).await.unwrap();
    let following: i32 = sqlx::query_scalar("SELECT pg_backend_pid()")
        .fetch_one(&mut *next)
        .await
        .unwrap();
    assert_eq!(following, pid);
    let idle: bool = sqlx::query_scalar(
        "SELECT xact_start IS NULL AND state = 'idle' FROM pg_stat_activity WHERE pid = $1",
    )
    .bind(pid)
    .fetch_one(&mut admin)
    .await
    .unwrap();
    assert!(idle);
    assert_eq!(close(&pool, Instant::now()).await, Err(Error::Deadline));
    drop(next);
    close(&pool, deadline()).await.unwrap();
}

#[tokio::test]
async fn standby() {
    let mut admin = direct("postgres").await;
    assert!(
        sqlx::query_scalar::<_, bool>("SELECT pg_is_in_recovery()")
            .fetch_one(&mut admin)
            .await
            .unwrap()
    );
    for (user, purpose) in [
        ("ledger_app", Purpose::AuthoritativeRead),
        ("ledger_app", Purpose::Application),
        ("ledger_worker", Purpose::Worker),
    ] {
        assert!(matches!(open(user, purpose).await, Err(Error::Target)));
    }
    assert!(matches!(migration().await, Err(Error::Target)));

    assert!(
        sqlx::query_scalar::<_, bool>("SELECT pg_promote(true, 10)")
            .fetch_one(&mut admin)
            .await
            .unwrap()
    );
    let pool = open("ledger_app", Purpose::AuthoritativeRead)
        .await
        .unwrap();
    close(&pool, deadline()).await.unwrap();
    migration().await.unwrap().close().await.unwrap();
    let mut webhook = direct("ledger_webhook").await;
    let auth: String = sqlx::query_scalar("SELECT system_user")
        .fetch_one(&mut webhook)
        .await
        .unwrap();
    assert_eq!(auth, "password:ledger_webhook");
    assert!(matches!(
        open("ledger_webhook", Purpose::Webhook).await,
        Err(Error::Target)
    ));
}

#[tokio::test]
async fn only_authoritative_reads_may_use_a_read_only_primary() {
    let mut admin = direct("postgres").await;
    admin
        .execute("ALTER DATABASE ledger SET default_transaction_read_only = on")
        .await
        .unwrap();
    let checks = tokio::spawn(read_only_checks()).await;
    admin
        .execute("ALTER DATABASE ledger RESET default_transaction_read_only")
        .await
        .unwrap();
    checks.unwrap();
}

async fn read_only_checks() {
    let read = open("ledger_app", Purpose::AuthoritativeRead)
        .await
        .unwrap();
    let cancel = CancellationToken::new();
    let mut conn = checkout(&read, deadline(), &cancel).await.unwrap();
    assert!(matches!(
        WriteTimeouts::default()
            .begin(&mut conn, deadline(), &cancel)
            .await,
        Err(Error::Target)
    ));
    release(conn, deadline(), &cancel).await.unwrap();
    check_access(
        &read,
        Access::Read,
        sqlx::query_scalar("SELECT TRUE"),
        deadline(),
        &cancel,
    )
    .await
    .unwrap();
    assert_eq!(
        check_access(
            &read,
            Access::Write,
            sqlx::query_scalar("SELECT TRUE"),
            deadline(),
            &cancel
        )
        .await,
        Err(Error::Target)
    );
    close(&read, deadline()).await.unwrap();
    for (user, purpose) in [
        ("ledger_app", Purpose::Application),
        ("ledger_worker", Purpose::Worker),
        ("ledger_webhook", Purpose::Webhook),
    ] {
        assert!(matches!(open(user, purpose).await, Err(Error::Target)));
    }
    assert!(matches!(migration().await, Err(Error::Target)));
}

#[tokio::test]
async fn grants_are_live_on_an_idle_backend_and_replacements_must_pass_session_checks() {
    let mut admin = direct("postgres").await;
    admin.execute("CREATE TABLE app.pool_test(id INT); GRANT SELECT(id) ON app.pool_test TO ledger_worker").await.unwrap();
    let cancel = CancellationToken::new();
    let pool = config("ledger_worker")
        .open_pool("ledger", Purpose::Worker, 2, deadline(), &cancel)
        .await
        .unwrap();
    let mut first = checkout(&pool, deadline(), &cancel).await.unwrap();
    let pid: i32 = sqlx::query_scalar("SELECT pg_backend_pid()")
        .fetch_one(&mut *first)
        .await
        .unwrap();
    release(first, deadline(), &cancel).await.unwrap();
    let check = || {
        let predicate = sqlx::query_scalar(
            "SELECT pg_backend_pid() = $1 AND has_column_privilege('app.pool_test','id','SELECT')",
        )
        .bind(pid);
        check_access(&pool, Access::Read, predicate, deadline(), &cancel)
    };
    check().await.unwrap();
    admin
        .execute("REVOKE SELECT(id) ON app.pool_test FROM ledger_worker")
        .await
        .unwrap();
    assert_eq!(check().await, Err(Error::Target));
    admin
        .execute("GRANT SELECT(id) ON app.pool_test TO ledger_worker")
        .await
        .unwrap();
    check().await.unwrap();

    let held = checkout(&pool, deadline(), &cancel).await.unwrap();
    admin
        .execute("GRANT CREATE ON SCHEMA app TO ledger_worker")
        .await
        .unwrap();
    let replacement = checkout(&pool, deadline(), &cancel).await;
    let initial = open("ledger_worker", Purpose::Worker).await;
    admin
        .execute("REVOKE CREATE ON SCHEMA app FROM ledger_worker")
        .await
        .unwrap();
    assert_eq!(replacement.unwrap_err(), Error::Target);
    assert_eq!(initial.unwrap_err(), Error::Target);
    let replacement = checkout(&pool, deadline(), &cancel).await.unwrap();
    release(replacement, deadline(), &cancel).await.unwrap();
    release(held, deadline(), &cancel).await.unwrap();
    close(&pool, deadline()).await.unwrap();
    admin.execute("DROP TABLE app.pool_test").await.unwrap();
}
