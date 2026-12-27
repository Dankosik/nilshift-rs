use std::{
    future::poll_fn,
    panic::AssertUnwindSafe,
    pin::{Pin, pin},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    task::{Context, Poll},
    time::Duration,
};

use axum::{
    body::{Body, Bytes},
    extract::{DefaultBodyLimit, Request, State},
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
    let upload = (!request.body().is_end_stream()).then(Arc::<Upload>::default);
    let mut response = match request.uri().path() {
        LIVE_PATH | READY_PATH if request.method() != PROBE_METHOD => (
            [(header::ALLOW, PROBE_METHOD.as_str())],
            Problem::MethodNotAllowed,
        )
            .into_response(),
        LIVE_PATH => ().into_response(),
        READY_PATH if request_slots.available_permits() == 0 || request_slots.is_closed() => {
            rejected()
        }
        READY_PATH => ().into_response(),
        _ => match request_slots.try_acquire() {
            Err(_) => rejected(),
            Ok(_permit) => run_request(request, next, limits, upload.as_ref()).await,
        },
    };
    if upload.is_some_and(|upload| !upload.end_stream_seen.load(Ordering::Relaxed)) {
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
    upload: Option<&Arc<Upload>>,
) -> Response {
    let deadline = Instant::now() + limits.request_timeout;
    if let Some(upload) = upload {
        request = request.map(|body| {
            Body::new(TrackedBody {
                body,
                upload: upload.clone(),
            })
        });
    }
    DefaultBodyLimit::max(limits.max_body_bytes).apply(&mut request);
    request
        .extensions_mut()
        .insert(BodyLimit(limits.max_body_bytes));
    let mut work = pin!(AssertUnwindSafe(next.run(request)).catch_unwind());
    let processing = poll_fn(|cx| {
        if let Some(upload) = upload {
            upload.frame_pending.store(false, Ordering::Relaxed);
        }
        work.as_mut().poll(cx)
    });
    match timeout_at(deadline, processing).await {
        Ok(Err(_)) => Problem::Internal.into_response(),
        Ok(Ok(reply)) if Instant::now() < deadline => reply,
        Err(_) if upload.is_some_and(|upload| upload.frame_pending.load(Ordering::Relaxed)) => {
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

#[derive(Default)]
struct Upload {
    end_stream_seen: AtomicBool,
    frame_pending: AtomicBool,
}

struct TrackedBody {
    body: Body,
    upload: Arc<Upload>,
}

impl Drop for TrackedBody {
    fn drop(&mut self) {
        self.upload.frame_pending.store(false, Ordering::Relaxed);
    }
}

impl HttpBody for TrackedBody {
    type Data = Bytes;
    type Error = axum::Error;

    fn poll_frame(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Bytes>, axum::Error>>> {
        let frame = Pin::new(&mut self.body).poll_frame(cx);
        self.upload
            .frame_pending
            .store(frame.is_pending(), Ordering::Relaxed);
        if matches!(frame, Poll::Ready(None)) || self.body.is_end_stream() {
            self.upload.end_stream_seen.store(true, Ordering::Relaxed);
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
