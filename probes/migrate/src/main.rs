#[tokio::main]
async fn main() -> Result<(), probe_db::Error> {
    let pool = probe_migrate::prepare_queue().await?;
    let result = probe_migrate::apply_service(&pool).await;
    pool.close().await;
    result
}
