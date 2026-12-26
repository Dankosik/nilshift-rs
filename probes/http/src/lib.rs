use axum::{
    Json, Router,
    body::Bytes,
    extract::{DefaultBodyLimit, FromRequestParts},
    http::{HeaderMap, HeaderValue, StatusCode, header, request::Parts},
    middleware,
    response::{IntoResponse, Response},
    routing::post,
};
use jsonwebtoken::{Algorithm, DecodingKey, Validation, decode};
use openapiv3::{OpenAPI, SecurityScheme};
use serde::Deserialize;
use serde_json::json;

pub const CONTRACT: &str = include_str!("../openapi.json");
const SCOPES: [&str; 2] = ["invitations.create", "invitations.get"];

pub fn mount(spec: &str, key: DecodingKey) -> Result<Router, &'static str> {
    let contract: OpenAPI = serde_json::from_str(spec).map_err(|_| "invalid specification")?;
    let scheme = contract
        .components
        .as_ref()
        .and_then(|c| c.security_schemes.get("oidc"))
        .and_then(|scheme| scheme.as_item());
    if !matches!(scheme, Some(SecurityScheme::OpenIDConnect { .. }))
        || contract.paths.paths.len() != 1
    {
        return Err("expected one path and OpenID Connect");
    }
    let mut operations = contract.operations();
    let Some((path, "post", operation)) = operations.next() else {
        return Err("expected POST");
    };
    if operations.next().is_some() || operation.operation_id.as_deref() != Some("checkInvitation") {
        return Err("unbound operation");
    }
    let Some([requirement]) = operation.security.as_deref() else {
        return Err("expected one explicit policy");
    };
    let scopes = requirement.get("oidc").ok_or("missing policy")?;
    if requirement.len() != 1
        || scopes.len() != SCOPES.len()
        || !SCOPES
            .iter()
            .all(|scope| scopes.iter().any(|actual| actual == scope))
    {
        return Err("scope mismatch");
    }
    Ok(Router::new()
        .route(path, post(check))
        .layer(DefaultBodyLimit::max(4096))
        .layer(middleware::map_response(normalize))
        .with_state(key))
}

#[derive(Deserialize)]
struct Claims {
    sub: String,
    scope: String,
}

struct Principal;

impl FromRequestParts<DecodingKey> for Principal {
    type Rejection = StatusCode;
    async fn from_request_parts(parts: &mut Parts, key: &DecodingKey) -> Result<Self, StatusCode> {
        let mut headers = parts.headers.get_all(header::AUTHORIZATION).iter();
        let value = headers.next().ok_or(StatusCode::UNAUTHORIZED)?;
        let (scheme, credential) = value
            .to_str()
            .ok()
            .and_then(|v| v.split_once(' '))
            .ok_or(StatusCode::BAD_REQUEST)?;
        if headers.next().is_some()
            || !scheme.eq_ignore_ascii_case("Bearer")
            || credential.trim().is_empty()
        {
            return Err(StatusCode::BAD_REQUEST);
        }
        let mut validation = Validation::new(Algorithm::EdDSA);
        validation.set_required_spec_claims(&["sub", "exp", "iss", "aud"]);
        validation.set_issuer(&["https://identity.example.invalid"]);
        validation.set_audience(&["invitations"]);
        validation.validate_nbf = true;
        validation.leeway = 0;
        let token = decode::<Claims>(credential.trim_start_matches(' '), key, &validation)
            .map_err(|_| StatusCode::UNAUTHORIZED)?;
        if token.header.typ.as_deref() != Some("at+jwt") || token.claims.sub.trim().is_empty() {
            return Err(StatusCode::UNAUTHORIZED);
        }
        if !SCOPES.iter().all(|required| {
            token
                .claims
                .scope
                .split(' ')
                .any(|actual| actual == *required)
        }) {
            return Err(StatusCode::FORBIDDEN);
        }
        Ok(Self)
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Check {
    team: String,
}

async fn check(_: Principal, headers: HeaderMap, body: Bytes) -> Result<StatusCode, StatusCode> {
    if !headers
        .get(header::CONTENT_TYPE)
        .is_some_and(|v| v.as_bytes().eq_ignore_ascii_case(b"application/json"))
    {
        return Err(StatusCode::UNSUPPORTED_MEDIA_TYPE);
    }
    if !body.trim_ascii_start().starts_with(b"{") {
        return Err(StatusCode::BAD_REQUEST);
    }
    let check: Check = serde_json::from_slice(&body).map_err(|_| StatusCode::BAD_REQUEST)?;
    if check.team.is_empty() {
        return Err(StatusCode::BAD_REQUEST);
    }
    Ok(StatusCode::NO_CONTENT)
}

async fn normalize(mut response: Response) -> Response {
    let status = response.status();
    if status.is_client_error() || status.is_server_error() {
        let allow = response.headers().get(header::ALLOW).cloned();
        response = (
            status,
            Json(json!({"status":status.as_u16(),"title":status.canonical_reason()})),
        )
            .into_response();
        let headers = response.headers_mut();
        headers.insert(
            header::CONTENT_TYPE,
            HeaderValue::from_static("application/problem+json"),
        );
        if status == StatusCode::UNAUTHORIZED {
            headers.insert(header::WWW_AUTHENTICATE, HeaderValue::from_static("Bearer"));
        }
        if let Some(value) = allow {
            headers.insert(header::ALLOW, value);
        }
    }
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}
