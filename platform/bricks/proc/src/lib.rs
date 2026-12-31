use std::{
    fmt,
    mem::DropGuard,
    panic::AssertUnwindSafe,
    pin::pin,
    sync::{Arc, Weak},
    time::Duration,
};

use futures_util::{FutureExt, future::BoxFuture};
use tokio::{
    sync::{Semaphore, mpsc, watch},
    time::{Instant, sleep_until, timeout_at},
};

pub mod budget;

#[derive(Clone, Copy)]
pub struct Limits {
    pub startup: Instant,
    pub max_users: usize,
    pub drain: Duration,
    pub cleanup: Duration,
}

pub struct Scope {
    stop: watch::Receiver<Option<Instant>>,
    drains: Vec<Step>,
    cleanup: Vec<Step>,
}

#[derive(Clone)]
pub struct Admission {
    users: mpsc::Sender<UserFailed>,
    stop: watch::Receiver<Option<Instant>>,
    scope: Weak<Scope>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rejected {
    Full,
    Stopped,
}

pub enum ServeError<E> {
    FailedWithHandlersDrained(E),
    DrainTimeout(E),
}

#[derive(PartialEq, Eq)]
pub enum Cause<E> {
    InvalidLimits,
    Cancelled,
    StartupTimeout,
    Startup(E),
    StartupPanicked,
    Running(E),
    RunningPanicked,
    UserFailed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shutdown {
    DrainTimeout,
    DrainFailed,
    CleanupTimeout,
    CleanupFailed,
    CleanupPanicked,
}

pub struct Failure<E> {
    pub cause: Option<Cause<E>>,
    pub shutdown: Option<Shutdown>,
}

impl<E> fmt::Debug for Cause<E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Cause::InvalidLimits => "invalid_limits",
            Cause::Cancelled => "startup_cancelled",
            Cause::StartupTimeout => "startup_timeout",
            Cause::Startup(_) => "startup_failed",
            Cause::StartupPanicked => "startup_panicked",
            Cause::Running(_) => "running_failed",
            Cause::RunningPanicked => "running_panicked",
            Cause::UserFailed => "user_failed",
        })
    }
}

impl<E> fmt::Debug for Failure<E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Failure")
            .field("cause", &self.cause)
            .field("shutdown", &self.shutdown)
            .finish()
    }
}

pub async fn run<T, E, F>(
    limits: Limits,
    stop: impl Future<Output = Instant>,
    prepare: impl AsyncFnOnce(&mut Scope) -> Result<T, E>,
    serve: impl FnOnce(T, Admission) -> F,
) -> Result<(), Failure<E>>
where
    F: Future<Output = Result<(), ServeError<E>>>,
{
    if !(1..=Semaphore::MAX_PERMITS).contains(&limits.max_users)
        || limits.drain.is_zero()
        || limits.cleanup.is_zero()
        || limits
            .startup
            .checked_add(limits.drain)
            .and_then(|at| at.checked_add(limits.cleanup))
            .is_none()
    {
        return Err(Failure {
            cause: Some(Cause::InvalidLimits),
            shutdown: None,
        });
    }
    let (withdraw, signal) = watch::channel(None);
    let mut scope = Scope {
        stop: signal,
        drains: Vec::new(),
        cleanup: Vec::new(),
    };
    let mut stop = pin!(stop.map(|at| at.min(Instant::now())));
    let check_startup = |stopped_at: Option<Instant>| {
        if stopped_at.is_some() {
            Err(Cause::Cancelled)
        } else if Instant::now() >= limits.startup {
            Err(Cause::StartupTimeout)
        } else {
            Ok(())
        }
    };
    let mut stopped_at = stop.as_mut().now_or_never();
    let startup = if let Err(cause) = check_startup(stopped_at) {
        Err(cause)
    } else {
        tokio::select! {
            biased;
            result = AssertUnwindSafe(async { prepare(&mut scope).await }).catch_unwind() => match result {
                Err(_) => Err(Cause::StartupPanicked),
                Ok(Err(error)) => Err(Cause::Startup(error)),
                Ok(Ok(ready)) => {
                    stopped_at = stop.as_mut().now_or_never();
                    check_startup(stopped_at).map(|()| ready)
                }
            },
            at = &mut stop => {
                stopped_at = Some(at);
                Err(Cause::Cancelled)
            },
            _ = sleep_until(limits.startup) => Err(Cause::StartupTimeout),
        }
    };
    let scope = Arc::new(scope);
    let (cause, drained) = match startup {
        Err(cause) => {
            let at = stopped_at.unwrap_or_else(Instant::now);
            withdraw.send_replace(Some(at));
            (
                Some(cause),
                at.checked_add(limits.drain).ok_or(Shutdown::DrainTimeout),
            )
        }
        Ok(ready) => supervise(limits, stop, &scope, withdraw, |work| serve(ready, work)).await,
    };
    let shutdown = match (drained, Arc::try_unwrap(scope)) {
        (Ok(deadline), Ok(scope)) => scope.shutdown(deadline, limits.cleanup).await.err(),
        (Ok(_), Err(_)) => Some(Shutdown::DrainFailed),
        (Err(error), _) => Some(error),
    };
    if cause.is_some() || shutdown.is_some() {
        return Err(Failure { cause, shutdown });
    }
    Ok(())
}

struct UserFailed;

impl Admission {
    pub fn is_open(&self) -> bool {
        !self.users.is_closed()
    }

    pub fn stopping(&self) -> impl Future<Output = Instant> + use<> {
        stopping(self.stop.clone())
    }

    pub fn spawn(&self, user: impl Future<Output = ()> + Send + 'static) -> Result<(), Rejected> {
        let permit = self
            .users
            .clone()
            .try_reserve_owned()
            .map_err(|error| match error {
                mpsc::error::TrySendError::Full(_) => Rejected::Full,
                mpsc::error::TrySendError::Closed(_) => Rejected::Stopped,
            })?;
        let scope = self.scope.upgrade().ok_or(Rejected::Stopped)?;
        let guard = DropGuard::new((scope, permit), |(scope, permit)| {
            drop(scope);
            permit.send(UserFailed);
        });
        tokio::spawn(async move {
            user.await;
            drop(DropGuard::dismiss(guard));
        });
        Ok(())
    }
}

async fn supervise<E, F>(
    limits: Limits,
    stop: impl Future<Output = Instant>,
    scope: &Arc<Scope>,
    withdraw: watch::Sender<Option<Instant>>,
    serve: impl FnOnce(Admission) -> F,
) -> (Option<Cause<E>>, Result<Instant, Shutdown>)
where
    F: Future<Output = Result<(), ServeError<E>>>,
{
    let (tx, mut users) = mpsc::channel(limits.max_users);
    let admission = Admission {
        users: tx,
        stop: scope.stop.clone(),
        scope: Arc::downgrade(scope),
    };
    let mut serving =
        pin!(AssertUnwindSafe(async { serve(admission.clone()).await }).catch_unwind());
    let mut started = false;
    let mut cause = None;
    let (at, result) = tokio::select! {
        biased;
        at = stop => (at, None),
        Some(UserFailed) = users.recv() => {
            cause = Some(Cause::UserFailed);
            (Instant::now(), None)
        }
        result = async {
            started = true;
            serving.as_mut().await
        } => (Instant::now(), Some(result)),
    };
    users.close();
    withdraw.send_replace(Some(at));
    let Some(deadline) = at.checked_add(limits.drain) else {
        return (cause, Err(Shutdown::DrainTimeout));
    };
    if !started {
        return (Some(Cause::Cancelled), Ok(deadline));
    }
    let drained = timeout_at(deadline, async {
        let result = match result {
            Some(result) => result,
            None => serving.await,
        };
        match result {
            Err(_) => {
                cause = Some(Cause::RunningPanicked);
                return Err(Shutdown::DrainFailed);
            }
            Ok(Err(ServeError::DrainTimeout(error))) => {
                cause = Some(Cause::Running(error));
                return Err(Shutdown::DrainTimeout);
            }
            Ok(Err(ServeError::FailedWithHandlersDrained(error))) => {
                cause = Some(Cause::Running(error));
            }
            Ok(Ok(())) => {}
        }
        while let Some(UserFailed) = users.recv().await {
            cause.get_or_insert(Cause::UserFailed);
        }
        Ok(deadline)
    })
    .await;
    match drained {
        Ok(result) if Instant::now() < deadline => (cause, result),
        _ => (cause, Err(Shutdown::DrainTimeout)),
    }
}

async fn stopping(mut stop: watch::Receiver<Option<Instant>>) -> Instant {
    match stop.wait_for(Option::is_some).await {
        Ok(value) => value.unwrap_or_else(Instant::now),
        Err(_) => Instant::now(),
    }
}

type Step = Box<dyn FnOnce(Instant) -> BoxFuture<'static, Result<(), Shutdown>> + Send + Sync>;

impl Scope {
    pub fn stopping(&self) -> impl Future<Output = Instant> + use<> {
        stopping(self.stop.clone())
    }

    pub fn on_drain<F>(&mut self, wait: impl FnOnce(Instant) -> F + Send + Sync + 'static)
    where
        F: Future<Output = Result<(), Shutdown>> + Send + 'static,
    {
        self.drains
            .push(Box::new(|deadline| wait(deadline).boxed()));
    }

    pub fn on_close<F>(&mut self, release: impl FnOnce(Instant) -> F + Send + Sync + 'static)
    where
        F: Future<Output = Result<(), Shutdown>> + Send + 'static,
    {
        self.cleanup
            .push(Box::new(|deadline| release(deadline).boxed()));
    }

    async fn shutdown(self, drain_deadline: Instant, cleanup: Duration) -> Result<(), Shutdown> {
        for drain in self.drains {
            match step(drain_deadline, drain).await {
                Ok(()) => {}
                Err(Shutdown::DrainTimeout | Shutdown::CleanupTimeout) => {
                    return Err(Shutdown::DrainTimeout);
                }
                Err(_) => return Err(Shutdown::DrainFailed),
            }
        }
        let deadline = Instant::now()
            .checked_add(cleanup)
            .ok_or(Shutdown::CleanupTimeout)?;
        let mut result = Ok(());
        for release in self.cleanup.into_iter().rev() {
            match step(deadline, release).await {
                Ok(()) => {}
                Err(Shutdown::CleanupFailed) => result = Err(Shutdown::CleanupFailed),
                Err(error) => return Err(error),
            }
        }
        result
    }
}

async fn step(deadline: Instant, action: Step) -> Result<(), Shutdown> {
    if Instant::now() >= deadline {
        return Err(Shutdown::CleanupTimeout);
    }
    let run = AssertUnwindSafe(async { action(deadline).await }).catch_unwind();
    match timeout_at(deadline, run).await {
        Ok(Ok(Err(error @ (Shutdown::DrainTimeout | Shutdown::DrainFailed)))) => Err(error),
        Ok(_) if Instant::now() >= deadline => Err(Shutdown::CleanupTimeout),
        Err(_) => Err(Shutdown::CleanupTimeout),
        Ok(Err(_)) => Err(Shutdown::CleanupPanicked),
        Ok(Ok(result)) => result,
    }
}
