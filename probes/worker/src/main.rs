use probe_db::Error;
use probe_job::{Action, Delivery};
use riverqueue::{
    Client, Job, MaintenanceConfig, QueueConfig, Retention, WorkContext, WorkOutcome, Workers,
    database::{PostgresDatabase, PostgresReindexConfig},
};
use sqlx::postgres::PgPoolOptions;
use std::time::Duration;
use tokio::signal::unix::{SignalKind, signal};

async fn deliver(context: WorkContext, job: Job<Delivery>) -> Result<WorkOutcome, Error> {
    match job.args.action {
        Action::Cancel => return Ok(WorkOutcome::Cancel),
        Action::Fail => return Err("planned failure".into()),
        Action::Confirm => {}
    }
    let client = context.client().ok_or("missing client")?;
    let db = client.database().as_postgres().ok_or("expected postgres")?;
    let mut tx = riverqueue::database::begin_postgres(db.pool()).await?;
    sqlx::query("INSERT INTO confirmations (id) VALUES ($1)")
        .bind(job.args.id)
        .execute(&mut *tx)
        .await?;
    context.job_complete_tx(&mut tx).await?;
    tx.commit().await?;
    Ok(WorkOutcome::Complete)
}

#[tokio::main]
async fn main() -> Result<(), Error> {
    let id = std::env::args().nth(1).ok_or("missing worker id")?;
    let mut term = signal(SignalKind::terminate())?;
    let pool = PgPoolOptions::new()
        .max_connections(8)
        .connect_with(probe_db::options("probe_worker")?)
        .await?;
    let mut workers = Workers::new();
    workers.add_fn(deliver)?;
    let tick = Duration::from_millis(250);
    let maintenance = MaintenanceConfig::default()
        .with_cancelled_job_retention(Retention::Keep)
        .with_discarded_job_retention(Retention::Keep)
        .with_job_cleaner_interval(tick)
        .with_rescuer_interval(tick)
        .with_scheduler_interval(tick)
        .with_elect_interval(tick)
        .with_rescue_after(Duration::from_secs(5));
    let db = PostgresDatabase::new(pool.clone())
        .with_reindex(PostgresReindexConfig::default().with_index_names(Vec::<String>::new()));
    let client = Client::builder(db)
        .id(id)
        .workers(workers)
        .queue(
            "default",
            QueueConfig::new(1).with_fetch_poll_interval(tick),
        )
        .job_timeout(Duration::from_secs(4))
        .maintenance(maintenance)
        .build()?;
    let mut run = client.start()?;
    tokio::select! {
        _ = term.recv() => tokio::time::timeout(Duration::from_secs(8), run.stop()).await??,
        result = run.wait() => {
            result?;
            return Err("worker exited early".into());
        }
    }
    pool.close().await;
    Ok(())
}
