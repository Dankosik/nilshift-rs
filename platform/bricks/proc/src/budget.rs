use std::time::Duration;

use tokio::time::Instant;

pub const CALLER_RESERVE: Duration = Duration::from_millis(50);

pub fn operation_deadline(parent: Option<Instant>, maximum: Duration) -> Option<Instant> {
    operation_deadline_with_reserve(parent, maximum, CALLER_RESERVE)
}

pub fn operation_deadline_with_reserve(
    parent: Option<Instant>,
    maximum: Duration,
    reserve: Duration,
) -> Option<Instant> {
    let now = Instant::now();
    let mut deadline = now.checked_add(maximum)?;
    if let Some(parent) = parent {
        deadline = deadline.min(parent.checked_sub(reserve)?);
    }
    (deadline > now).then_some(deadline)
}

#[derive(Clone, Copy, Debug)]
pub struct Write {
    pub timeout: Duration,
    pub acquire_timeout: Duration,
    pub slow_acquire_threshold: Duration,
    pub commit_reserve: Duration,
    pub minimum_request: Duration,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WriteError {
    AcquireTimeout,
    SlowAcquireThreshold,
    CommitReserve,
    Timeout,
    RequestTimeout,
}

impl Default for Write {
    fn default() -> Self {
        Self {
            timeout: Duration::from_millis(1350),
            acquire_timeout: Duration::from_millis(50),
            slow_acquire_threshold: Duration::from_millis(10),
            commit_reserve: Duration::from_millis(550),
            minimum_request: Duration::ZERO,
        }
    }
}

impl Write {
    pub fn full_write_budget(&self) -> Result<Duration, WriteError> {
        if self.acquire_timeout.is_zero() {
            return Err(WriteError::AcquireTimeout);
        }
        if self.slow_acquire_threshold.is_zero() {
            return Err(WriteError::SlowAcquireThreshold);
        }
        if self.commit_reserve.is_zero() {
            return Err(WriteError::CommitReserve);
        }
        if self.timeout <= self.commit_reserve {
            return Err(WriteError::Timeout);
        }
        self.timeout
            .checked_add(CALLER_RESERVE)
            .ok_or(WriteError::Timeout)
    }

    pub fn request_timeout_floor(&self) -> Result<Duration, WriteError> {
        self.full_write_budget()?;
        Ok((self.commit_reserve + CALLER_RESERVE).max(self.minimum_request))
    }

    pub fn validate_request_timeout(&self, request: Duration) -> Result<(), WriteError> {
        if request <= self.request_timeout_floor()? || Instant::now().checked_add(request).is_none()
        {
            return Err(WriteError::RequestTimeout);
        }
        Ok(())
    }
}
