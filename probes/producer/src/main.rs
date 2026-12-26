use probe_db::Error;
use probe_job::Action;
use probe_producer::{Commands, Outcome};
use sqlx::postgres::PgPoolOptions;
use std::time::Duration;

#[tokio::main]
async fn main() -> Result<(), Error> {
    let mut args = std::env::args().skip(1);
    let key = args.next().ok_or("missing request key")?.parse()?;
    let action = match args.next().as_deref() {
        Some("confirm") => Action::Confirm,
        Some("cancel") => Action::Cancel,
        Some("fail") => Action::Fail,
        _ => return Err("expected confirm, cancel or fail".into()),
    };
    let pool = PgPoolOptions::new()
        .max_connections(1)
        .acquire_timeout(Duration::from_secs(3))
        .connect_with(probe_db::options("probe_producer")?)
        .await?;
    let mut commands = Commands::new(pool.clone())?;
    let reply = commands.submit(key, action)?;
    commands.drain().await?;
    let outcome = reply.await??;
    pool.close().await;
    println!("{outcome:?}");
    match outcome {
        Outcome::Created(_) | Outcome::Replay(_) => Ok(()),
        _ => Err("command not confirmed".into()),
    }
}
