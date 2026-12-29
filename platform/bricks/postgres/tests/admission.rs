use std::time::Duration;

use postgres::{Error, checkout, close};
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

#[tokio::test]
async fn cancellation_and_deadline_take_priority_over_an_immediately_closed_pool() {
    let pool = PgPoolOptions::new().connect_lazy_with(PgConnectOptions::new_without_pgpass());
    let deadline = Instant::now() + Duration::from_secs(5);
    close(&pool, deadline).await.unwrap();
    let token = CancellationToken::new();
    assert!(matches!(
        checkout(&pool, deadline, &token).await,
        Err(Error::Unavailable)
    ));
    assert!(matches!(
        checkout(&pool, Instant::now(), &token).await,
        Err(Error::Deadline)
    ));
    token.cancel();
    assert!(matches!(
        checkout(&pool, deadline, &token).await,
        Err(Error::Cancelled)
    ));
}
