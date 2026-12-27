use axum::{
    Router,
    body::{Body, Bytes},
    extract::{DefaultBodyLimit, FromRequest, Request, rejection::BytesRejection},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use serde::{Serialize, de::DeserializeOwned};
use serde_json::json;

mod admission;
mod http1;
mod server;

pub use admission::was_admission_rejected;
pub use server::{InvalidLimits, Limits, Server, ServerError, Transport};

const JSON: HeaderValue = HeaderValue::from_static("application/json");
const PROBLEM_JSON: HeaderValue = HeaderValue::from_static("application/problem+json");
const NO_STORE: (header::HeaderName, HeaderValue) =
    (header::CACHE_CONTROL, HeaderValue::from_static("no-store"));

#[derive(Clone, Copy)]
pub struct BodyLimit(pub usize);

pub struct JsonObject<T>(pub T);

pub struct JsonResponse<T>(pub T);

pub enum Problem {
    InvalidRequest,
    NotFound,
    MethodNotAllowed,
    TooLarge,
    UnsupportedMediaType,
    RequestTimeout,
    Unavailable,
    Internal,
    Custom {
        status: StatusCode,
        code: &'static str,
    },
}

pub fn with_fallbacks(router: Router) -> Router {
    router
        .fallback(|| async { Problem::NotFound })
        .method_not_allowed_fallback(|| async { Problem::MethodNotAllowed })
}

impl From<BytesRejection> for Problem {
    fn from(error: BytesRejection) -> Self {
        match error.status() {
            StatusCode::PAYLOAD_TOO_LARGE => Self::TooLarge,
            _ => Self::InvalidRequest,
        }
    }
}

impl IntoResponse for Problem {
    fn into_response(self) -> Response {
        let (status, code) = match self {
            Self::InvalidRequest => (StatusCode::BAD_REQUEST, "invalid_request"),
            Self::NotFound => (StatusCode::NOT_FOUND, "not_found"),
            Self::MethodNotAllowed => (StatusCode::METHOD_NOT_ALLOWED, "method_not_allowed"),
            Self::TooLarge => (StatusCode::PAYLOAD_TOO_LARGE, "too_large"),
            Self::UnsupportedMediaType => {
                (StatusCode::UNSUPPORTED_MEDIA_TYPE, "unsupported_media_type")
            }
            Self::RequestTimeout => (StatusCode::REQUEST_TIMEOUT, "request_timeout"),
            Self::Unavailable => (StatusCode::SERVICE_UNAVAILABLE, "unavailable"),
            Self::Internal => (StatusCode::INTERNAL_SERVER_ERROR, "internal"),
            Self::Custom { status, code } => (status, code),
        };
        let body = json!({
            "status": status.as_u16(),
            "code": code,
            "title": status.canonical_reason().unwrap_or("Request failed")
        });
        (
            status,
            [(header::CONTENT_TYPE, PROBLEM_JSON), NO_STORE],
            Body::from(body.to_string()),
        )
            .into_response()
    }
}

impl<T: Serialize> IntoResponse for JsonResponse<T> {
    fn into_response(self) -> Response {
        let Ok(body) = serde_json::to_vec(&self.0) else {
            return Problem::Internal.into_response();
        };
        ([(header::CONTENT_TYPE, JSON), NO_STORE], Body::from(body)).into_response()
    }
}

impl<S: Send + Sync, T: DeserializeOwned> FromRequest<S> for JsonObject<T> {
    type Rejection = Problem;

    async fn from_request(mut request: Request, state: &S) -> Result<Self, Problem> {
        let limit_bytes = validate_json_headers_and_get_body_limit(&request)?;
        DefaultBodyLimit::max(limit_bytes).apply(&mut request);
        let bytes = Bytes::from_request(request, state).await?;
        if !bytes.trim_ascii_start().starts_with(b"{") {
            return Err(Problem::InvalidRequest);
        }
        serde_json::from_slice(&bytes)
            .map(Self)
            .map_err(|_| Problem::InvalidRequest)
    }
}

fn validate_json_headers_and_get_body_limit(request: &Request) -> Result<usize, Problem> {
    let headers = request.headers();
    if !has_supported_json_headers(headers) {
        return Err(Problem::UnsupportedMediaType);
    }
    let &BodyLimit(limit) = request.extensions().get().ok_or(Problem::Internal)?;
    if let Some(length) = headers.get(header::CONTENT_LENGTH) {
        let length = length
            .to_str()
            .ok()
            .and_then(|v| v.parse::<u64>().ok())
            .ok_or(Problem::InvalidRequest)?;
        if length > limit as u64 {
            return Err(Problem::TooLarge);
        }
    }
    Ok(limit)
}

fn has_supported_json_headers(headers: &HeaderMap) -> bool {
    let mut types = headers.get_all(header::CONTENT_TYPE).iter();
    let Some(value) = types.next() else {
        return false;
    };
    if types.next().is_some() || headers.contains_key(header::CONTENT_ENCODING) {
        return false;
    }
    if value.as_bytes().eq_ignore_ascii_case(JSON.as_bytes()) {
        return true;
    }
    let Ok(value) = value.to_str() else {
        return false;
    };
    let mut parts = value.split(';').map(|part| part.trim_matches([' ', '\t']));
    if !parts
        .next()
        .is_some_and(|kind| kind.as_bytes().eq_ignore_ascii_case(JSON.as_bytes()))
    {
        return false;
    }
    let mut parameters = parts.filter(|part| !part.is_empty());
    let Some(parameter) = parameters.next() else {
        return true;
    };
    let Some((name, value)) = parameter.split_once('=') else {
        return false;
    };
    parameters.next().is_none() && name.eq_ignore_ascii_case("charset") && is_utf8_charset(value)
}

fn is_utf8_charset(value: &str) -> bool {
    let quoted = value.strip_circumfix('"', '"');
    let mut bytes = quoted.unwrap_or(value).bytes();
    let decoded = std::iter::from_fn(move || match bytes.next()? {
        b'\\' if quoted.is_some() => Some(bytes.next().unwrap_or(b'\\')),
        byte => Some(byte),
    })
    .map(|byte| byte.to_ascii_lowercase());
    decoded.clone().eq(b"utf-8".iter().copied()) || decoded.eq(b"csutf8".iter().copied())
}
