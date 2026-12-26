use std::{process::ExitCode, time::Duration};

use axum::{
    Router,
    body::{Body, Bytes, to_bytes},
    routing::{get, post},
};

fn main() -> ExitCode {
    http_api::run("process-fixture", || {
        Router::new()
            .route("/hold", post(hold))
            .route("/work", post(work))
            .route("/panic", post(panic_in_handler))
            .route("/stuck", post(non_cooperative))
            .route("/pending", post(std::future::pending::<()>))
            .route("/large", get(|| async { vec![1u8; 16 * 1024 * 1024] }))
    })
}

async fn hold(body: Body) -> Result<Bytes, ()> {
    println!("entered");
    to_bytes(body, 64).await.map_err(|_| ())
}

async fn work() {
    println!("worked");
}

async fn panic_in_handler() {
    panic!("sensitive-panic");
}

async fn non_cooperative() {
    tokio::task::block_in_place(|| {
        let (_sender, receiver) = std::sync::mpsc::channel::<()>();
        println!("blocked");
        let _ = receiver.recv_timeout(Duration::from_secs(30));
    });
}
