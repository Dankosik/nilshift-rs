use axum::{Router, routing::post};
use serde::{Deserialize, Deserializer, Serialize};
use web::{JsonObject, JsonResponse};

pub fn router() -> Router {
    Router::new()
        .route("/v1/double", post(double))
        .with_state(())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DoubleRequest {
    #[serde(deserialize_with = "integer_token")]
    value: i32,
}

fn integer_token<'de, D: Deserializer<'de>>(input: D) -> Result<i32, D::Error> {
    i32::try_from(i128::deserialize(input)?).map_err(serde::de::Error::custom)
}

#[derive(Serialize)]
struct DoubleResponse {
    result: i64,
}

async fn double(JsonObject(input): JsonObject<DoubleRequest>) -> JsonResponse<DoubleResponse> {
    JsonResponse(DoubleResponse {
        result: i64::from(input.value) * 2,
    })
}
