use std::{
    mem::DropGuard,
    panic::AssertUnwindSafe,
    pin::pin,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use axum::{
    extract::{DefaultBodyLimit, Request, State},
    http::{HeaderValue, Method, StatusCode, header},
    middleware::Next,
    response::{IntoResponse, Response},
};
use futures_util::FutureExt;
use hyper::body::Body as _;
use tokio::{
    sync::Semaphore,
    time::{Instant, timeout_at},
};

use crate::{BodyLimit, Problem};

#[derive(Clone, Default)]
pub(super) struct JsonUpload(Arc<AtomicBool>);

impl JsonUpload {
    pub(super) fn reading(self) -> impl Drop {
        self.0.store(true, Ordering::Relaxed);
        DropGuard::new(self, |upload| upload.0.store(false, Ordering::Relaxed))
    }
}

const LIVE_PATH: &str = "/livez";
const READY_PATH: &str = "/readyz";
const PROBE_METHOD: Method = Method::GET;

#[derive(Clone, Copy)]
pub(super) struct RequestLimits {
    pub(super) request_timeout: Duration,
    pub(super) max_body_bytes: usize,
}

#[derive(Clone, Copy)]
struct AdmissionRejected;

pub fn was_admission_rejected(response: &Response) -> bool {
    response.extensions().get::<AdmissionRejected>().is_some()
}

pub(super) async fn admit(
    State((request_slots, limits)): State<(Arc<Semaphore>, RequestLimits)>,
    request: Request,
    next: Next,
) -> Response {
    let has_body = !request.body().is_end_stream();
    let mut response = match request.uri().path() {
        LIVE_PATH | READY_PATH if request.method() != PROBE_METHOD => (
            [(header::ALLOW, PROBE_METHOD.as_str())],
            Problem::MethodNotAllowed,
        )
            .into_response(),
        LIVE_PATH => ().into_response(),
        READY_PATH if request_slots.is_closed() => rejected(),
        READY_PATH => ().into_response(),
        _ => match request_slots.try_acquire() {
            Err(_) => rejected(),
            Ok(_permit) => run_request(request, next, limits, has_body).await,
        },
    };
    if has_body
        && (was_admission_rejected(&response)
            || matches!(
                response.status(),
                StatusCode::REQUEST_TIMEOUT
                    | StatusCode::PAYLOAD_TOO_LARGE
                    | StatusCode::UNSUPPORTED_MEDIA_TYPE
            ))
    {
        response
            .headers_mut()
            .insert(header::CONNECTION, HeaderValue::from_static("close"));
    }
    response
}

async fn run_request(
    mut request: Request,
    next: Next,
    limits: RequestLimits,
    has_body: bool,
) -> Response {
    let deadline = Instant::now() + limits.request_timeout;
    let upload = has_body.then(JsonUpload::default);
    if let Some(upload) = &upload {
        request.extensions_mut().insert(upload.clone());
    }
    DefaultBodyLimit::max(limits.max_body_bytes).apply(&mut request);
    request
        .extensions_mut()
        .insert(BodyLimit(limits.max_body_bytes));
    let mut work = pin!(AssertUnwindSafe(next.run(request)).catch_unwind());
    match timeout_at(deadline, &mut work).await {
        Ok(Err(_)) => Problem::Internal.into_response(),
        Ok(Ok(reply)) if Instant::now() < deadline => reply,
        Err(_) if upload.is_some_and(|upload| upload.0.load(Ordering::Relaxed)) => {
            Problem::RequestTimeout.into_response()
        }
        Ok(Ok(_)) | Err(_) => Problem::Unavailable.into_response(),
    }
}

fn rejected() -> Response {
    let mut response = Problem::Unavailable.into_response();
    response.extensions_mut().insert(AdmissionRejected);
    response
}
