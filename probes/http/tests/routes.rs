use aws_lc_rs::{
    rand::SystemRandom,
    signature::{Ed25519KeyPair, KeyPair},
};
use axum::{
    Router,
    body::{Body, to_bytes},
    http::{Request, StatusCode, header},
    response::Response,
};
use jsonwebtoken::{Algorithm, DecodingKey, EncodingKey, Header, encode};
use probe_http::{CONTRACT, mount};
use serde_json::{Value, json};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    time::{Duration, timeout},
};
use tower::ServiceExt;

struct Issuer {
    key: EncodingKey,
    verify: DecodingKey,
}

impl Issuer {
    fn new() -> Self {
        let der = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new()).unwrap();
        let kp = Ed25519KeyPair::from_pkcs8(der.as_ref()).unwrap();
        Self {
            key: EncodingKey::from_ed_der(der.as_ref()),
            verify: DecodingKey::from_ed_der(kp.public_key().as_ref()),
        }
    }
    fn token(&self, typ: &str, claims: Value) -> String {
        let mut h = Header::new(Algorithm::EdDSA);
        h.typ = Some(typ.to_owned());
        encode(&h, &claims, &self.key).unwrap()
    }
    fn app(&self) -> Router {
        mount(CONTRACT, self.verify.clone()).unwrap()
    }
}

fn claims() -> Value {
    json!({"iss":"https://identity.example.invalid","aud":"invitations","sub":"user",
        "scope":"invitations.get invitations.create","exp":jsonwebtoken::get_current_timestamp()+300})
}

async fn post(app: Router, token: &str, input: &[u8]) -> Response {
    app.oneshot(
        Request::post("/v1/invitation-checks")
            .header(header::AUTHORIZATION, format!("Bearer {token}"))
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(input.to_vec()))
            .unwrap(),
    )
    .await
    .unwrap()
}

async fn problem(response: Response, status: StatusCode) {
    assert_eq!(response.status(), status);
    assert_eq!(
        response.headers()[header::CONTENT_TYPE],
        "application/problem+json"
    );
    assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
    if status == 401 {
        assert_eq!(response.headers()[header::WWW_AUTHENTICATE], "Bearer");
    }
    let bytes = to_bytes(response.into_body(), 1024).await.unwrap();
    let value: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(value["status"], status.as_u16());
    assert_eq!(value["title"], status.canonical_reason().unwrap());
    assert_eq!(value.as_object().unwrap().len(), 2);
}

#[test]
fn rejects_missing_or_incompatible_policy_before_listening() {
    let signer = Issuer::new();
    for change in [
        json!([]),
        json!([{}]),
        json!([{"oidc":["invitations.get"]}]),
        json!([{"oidc":["invitations.create","invitations.get"]},{}]),
    ] {
        let mut spec: Value = serde_json::from_str(CONTRACT).unwrap();
        spec["paths"]["/v1/invitation-checks"]["post"]["security"] = change;
        assert!(mount(&spec.to_string(), signer.verify.clone()).is_err());
    }
    for field in ["operationId", "security"] {
        let mut spec: Value = serde_json::from_str(CONTRACT).unwrap();
        spec["paths"]["/v1/invitation-checks"]["post"]
            .as_object_mut()
            .unwrap()
            .remove(field);
        assert!(mount(&spec.to_string(), signer.verify.clone()).is_err());
    }
    let mut spec: Value = serde_json::from_str(CONTRACT).unwrap();
    spec["paths"]["/unexpected"] = spec["paths"]["/v1/invitation-checks"].clone();
    assert!(mount(&spec.to_string(), signer.verify).is_err());
}

#[tokio::test]
async fn authenticated_profile_and_scopes_precede_body() {
    let signer = Issuer::new();
    let mut wrong = claims();
    wrong["scope"] = json!("invitations.get");
    problem(
        post(signer.app(), &signer.token("at+jwt", wrong), b"{").await,
        StatusCode::FORBIDDEN,
    )
    .await;
    for (field, value) in [
        ("iss", json!("https://other.invalid")),
        ("aud", json!("elsewhere")),
        ("exp", json!(1)),
        ("sub", json!("")),
    ] {
        let mut input = claims();
        input[field] = value;
        problem(
            post(signer.app(), &signer.token("at+jwt", input), b"{").await,
            StatusCode::UNAUTHORIZED,
        )
        .await;
    }
    for token in [
        signer.token("JWT", claims()),
        Issuer::new().token("at+jwt", claims()),
    ] {
        problem(
            post(signer.app(), &token, b"{").await,
            StatusCode::UNAUTHORIZED,
        )
        .await;
    }
}

#[tokio::test]
async fn only_the_contract_shape_is_accepted() {
    let signer = Issuer::new();
    let auth = signer.token("at+jwt", claims());
    let response = post(signer.app(), &auth, br#"{"team":"ops"}"#).await;
    assert_eq!(response.status(), 204);
    assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
    for invalid in [
        br#"{"team":"ops","other":"secret"}"#.as_slice(),
        br#"{"team":"a","team":"b"}"#,
        br#"{"team":"a"}{}"#,
        br#"["a"]"#,
        br#"{"team":""}"#,
        b"{\"team\":\"\xff\"}",
        b"{}",
    ] {
        problem(
            post(signer.app(), &auth, invalid).await,
            StatusCode::BAD_REQUEST,
        )
        .await;
    }
    problem(
        post(signer.app(), &auth, &[b'x'; 4097]).await,
        StatusCode::PAYLOAD_TOO_LARGE,
    )
    .await;
}

#[tokio::test]
async fn method_errors_and_ambiguous_credentials_are_sanitized() {
    let issuer = Issuer::new();
    let auth = format!("Bearer {}", issuer.token("at+jwt", claims()));
    let request = Request::post("/v1/invitation-checks")
        .header(header::AUTHORIZATION, auth.clone())
        .header(header::AUTHORIZATION, auth.clone())
        .body(Body::empty())
        .unwrap();
    problem(
        issuer.app().oneshot(request).await.unwrap(),
        StatusCode::BAD_REQUEST,
    )
    .await;
    let request = Request::post("/v1/invitation-checks")
        .header(header::AUTHORIZATION, auth)
        .body(Body::empty())
        .unwrap();
    problem(
        issuer.app().oneshot(request).await.unwrap(),
        StatusCode::UNSUPPORTED_MEDIA_TYPE,
    )
    .await;
    for method in ["GET", "HEAD"] {
        let response = issuer
            .app()
            .oneshot(
                Request::builder()
                    .method(method)
                    .uri("/v1/invitation-checks")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.headers()[header::ALLOW], "POST");
        assert_eq!(response.status(), StatusCode::METHOD_NOT_ALLOWED);
        if method == "GET" {
            problem(response, StatusCode::METHOD_NOT_ALLOWED).await;
        }
    }
}

#[tokio::test]
async fn rejects_unauthenticated_upload_without_waiting_for_body() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let app = Issuer::new().app();
    let (stop, shutdown) = tokio::sync::oneshot::channel::<()>();
    let task = tokio::spawn(async move {
        axum::serve(listener, app)
            .with_graceful_shutdown(async {
                let _ = shutdown.await;
            })
            .await
            .unwrap();
    });
    let mut client = TcpStream::connect(addr).await.unwrap();
    client.write_all(b"POST /v1/invitation-checks HTTP/1.1\r\nHost: localhost\r\nContent-Length: 42\r\nContent-Type: application/json\r\nConnection: close\r\n\r\n").await.unwrap();
    let mut reply = Vec::new();
    timeout(Duration::from_secs(3), client.read_to_end(&mut reply))
        .await
        .unwrap()
        .unwrap();
    stop.send(()).unwrap();
    timeout(Duration::from_secs(3), task)
        .await
        .unwrap()
        .unwrap();
    let reply = String::from_utf8(reply).unwrap().to_lowercase();
    assert!(reply.starts_with("http/1.1 401 "));
    assert!(reply.contains("www-authenticate: bearer"));
}
