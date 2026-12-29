#![cfg(feature = "integration")]

use std::{env, fs, future::pending, net::SocketAddr, path::PathBuf, time::Duration};

use migrate::{Check, File, Plan};
use serde::Deserialize;
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Settings {
    address: SocketAddr,
    user: String,
}

#[tokio::test]
async fn one_shot_release_uses_a_verified_session_and_rechecks_on_restart() {
    let files = PathBuf::from(env::var_os("POOL_FILES").expect("use just test-storage"));
    let port = env::var("POOL_PORT").unwrap();
    let path = files.join("release.toml");
    fs::write(
        &path,
        format!("address = '127.0.0.1:{port}'\nuser = 'ledger_migrator'\n"),
    )
    .unwrap();
    let plan = Plan::new(
        "ledger",
        &[File {
            filename: "00001_snapshot.sql",
            sql: "CREATE TABLE app.snapshot (id int PRIMARY KEY);
                  INSERT INTO app.snapshot VALUES (42);
                  GRANT SELECT ON app.snapshot TO ledger_app",
        }],
        &[Check {
            name: "snapshot.published",
            sql: "SELECT has_table_privilege('ledger_app', 'app.snapshot', 'SELECT')
                  AND (SELECT count(*) FROM app.snapshot WHERE id = 42) = 1",
        }],
    )
    .unwrap();

    for expected in [1, 0] {
        let settings: Settings = config::load_settings(&path).unwrap();
        let config = postgres::Config {
            address: settings.address,
            database: "ledger",
            user: &settings.user,
            password: config::read_secret(&files.join("ledger_migrator"), "password").unwrap(),
            roots: tls::load_roots(&files.join("ca.pem"), "ca").unwrap(),
            max_connections: 1,
            timeouts: Default::default(),
        };
        let deadline = Instant::now() + Duration::from_secs(5);
        proc::run(
            proc::Limits {
                startup: deadline,
                drain: Duration::from_secs(2),
                cleanup: Duration::from_secs(1),
                max_users: 1,
            },
            pending(),
            async |_| {
                config
                    .connect_migrator("ledger", deadline, &CancellationToken::new())
                    .await
                    .map_err(|error| error.to_string())
            },
            |session, _| async {
                let applied = plan
                    .run(session, deadline)
                    .await
                    .map_err(|error| proc::ServeError::Failed(error.to_string()))?;
                assert_eq!(applied, expected);
                Ok(())
            },
        )
        .await
        .unwrap();
    }
}
