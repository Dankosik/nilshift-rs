use axum::{
    Extension, Router,
    body::{Body, to_bytes},
    http::{Request, header},
    response::Response,
};
use serde_json::{Value, json};
use tower::ServiceExt;
use web::{BodyLimit, with_fallbacks};

fn app(limit: usize) -> Router {
    with_fallbacks(standalone::router()).layer(Extension(BodyLimit(limit)))
}

async fn post(body: impl Into<Body>) -> Response {
    app(128)
        .oneshot(
            Request::post("/v1/double")
                .header(header::CONTENT_TYPE, "application/json")
                .body(body.into())
                .unwrap(),
        )
        .await
        .unwrap()
}

async fn json_body(response: Response, status: u16, media: &str) -> Value {
    assert_eq!(response.status(), status);
    assert_eq!(response.headers()[header::CONTENT_TYPE], media);
    assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
    let bytes = to_bytes(response.into_body(), 1024).await.unwrap();
    serde_json::from_slice(&bytes).unwrap()
}

#[tokio::test]
async fn widens_before_doubling() {
    for (input, result) in [
        (0, 0),
        (5, 10),
        (i32::MIN, -4294967296_i64),
        (i32::MAX, 4294967294),
    ] {
        let response = post(json!({"value": input}).to_string()).await;
        assert_eq!(
            json_body(response, 200, "application/json").await,
            json!({"result": result})
        );
    }
}
