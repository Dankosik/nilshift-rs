use axum::{Router, routing::post};
use serde::{Deserialize, Serialize};
use web::Json;

pub fn router() -> Router {
    Router::new().route("/v1/double", post(double))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DoubleRequest {
    value: i32,
}

#[derive(Serialize)]
struct DoubleResponse {
    result: i64,
}

async fn double(Json(input): Json<DoubleRequest>) -> Json<DoubleResponse> {
    Json(DoubleResponse {
        result: i64::from(input.value) * 2,
    })
}
