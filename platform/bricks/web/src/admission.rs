use std::{
    panic::AssertUnwindSafe,
    pin::Pin,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    task::{Context, Poll},
    time::Duration,
};

use axum::{
    body::{Body, Bytes},
    extract::{Request, State},
    http::{HeaderValue, Method, header},
    middleware::Next,
    response::{IntoResponse, Response},
};
use futures_util::FutureExt;
use hyper::body::{Body as HttpBody, Frame, SizeHint};
use tokio::{
    sync::Semaphore,
    time::{Instant, timeout_at},
};

use crate::{BodyLimit, Problem};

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
    let body_end = if request.body().is_end_stream() {
        BodyEnd::Complete
    } else {
        BodyEnd::Tracking(Arc::new(AtomicBool::new(false)))
    };
    let mut response = match request.uri().path() {
        LIVE_PATH | READY_PATH if request.method() != PROBE_METHOD => (
            [(header::ALLOW, PROBE_METHOD.as_str())],
            Problem::MethodNotAllowed,
        )
            .into_response(),
        LIVE_PATH => ().into_response(),
        path => match request_slots.try_acquire() {
            Err(_) => rejected(),
            Ok(permit) if path == READY_PATH => {
                drop(permit);
                ().into_response()
            }
            Ok(_permit) => run_request(request, next, limits, &body_end).await,
        },
    };
    if !body_end.is_complete() {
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
    body_end: &BodyEnd,
) -> Response {
    let deadline = Instant::now() + limits.request_timeout;
    if let BodyEnd::Tracking(body_ended) = body_end {
        request = request.map(|body| {
            Body::new(EndTrackingBody {
                body,
                body_ended: body_ended.clone(),
            })
        });
    }
    request
        .extensions_mut()
        .insert(BodyLimit(limits.max_body_bytes));
    let work = AssertUnwindSafe(next.run(request)).catch_unwind();
    match timeout_at(deadline, work).await {
        Ok(Err(_)) => Problem::Internal.into_response(),
        Ok(Ok(reply)) if Instant::now() < deadline => reply,
        Ok(Ok(_)) | Err(_) => {
            let problem = if body_end.is_complete() {
                Problem::Unavailable
            } else {
                Problem::RequestTimeout
            };
            problem.into_response()
        }
    }
}

fn rejected() -> Response {
    let mut response = Problem::Unavailable.into_response();
    response.extensions_mut().insert(AdmissionRejected);
    response
}

enum BodyEnd {
    Complete,
    Tracking(Arc<AtomicBool>),
}

impl BodyEnd {
    fn is_complete(&self) -> bool {
        match self {
            Self::Complete => true,
            Self::Tracking(ended) => ended.load(Ordering::Relaxed),
        }
    }
}

struct EndTrackingBody {
    body: Body,
    body_ended: Arc<AtomicBool>,
}

impl HttpBody for EndTrackingBody {
    type Data = Bytes;
    type Error = axum::Error;

    fn poll_frame(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Bytes>, axum::Error>>> {
        let frame = Pin::new(&mut self.body).poll_frame(cx);
        if matches!(frame, Poll::Ready(None)) || self.body.is_end_stream() {
            self.body_ended.store(true, Ordering::Relaxed);
        }
        frame
    }

    fn is_end_stream(&self) -> bool {
        self.body.is_end_stream()
    }

    fn size_hint(&self) -> SizeHint {
        self.body.size_hint()
    }
}
