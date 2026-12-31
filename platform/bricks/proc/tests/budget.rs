use std::time::Duration;

use proc::budget::{Write, WriteError, operation_deadline, operation_deadline_with_reserve};
use tokio::time::Instant;

#[tokio::test(start_paused = true)]
async fn operation_caps_share_the_parent_and_leave_positive_time_for_a_reply() {
    let ms = Duration::from_millis;
    let now = Instant::now();
    assert_eq!(operation_deadline(None, ms(200)), Some(now + ms(200)));
    let parent = Some(now + ms(300));
    assert_eq!(operation_deadline(parent, ms(1000)), Some(now + ms(250)));
    assert_eq!(operation_deadline(parent, ms(150)), Some(now + ms(150)));
    assert_eq!(
        operation_deadline_with_reserve(parent, ms(300), ms(125)),
        Some(now + ms(175))
    );
    assert_eq!(operation_deadline(Some(now + ms(50)), ms(100)), None);
    assert_eq!(operation_deadline(None, Duration::ZERO), None);
    assert_eq!(operation_deadline(None, Duration::MAX), None);
}

#[test]
fn request_timeout_floor_keeps_submillisecond_work_time() {
    let ms = Duration::from_millis;
    let mut write = Write::default();
    assert_eq!(write.request_timeout_floor(), Ok(ms(600)));
    assert_eq!(write.full_write_budget(), Ok(ms(1400)));
    assert_eq!(
        write.validate_request_timeout(ms(600)),
        Err(WriteError::RequestTimeout)
    );
    assert_eq!(write.validate_request_timeout(ms(601)), Ok(()));
    write.commit_reserve = ms(551) - Duration::from_nanos(1);
    assert_eq!(write.validate_request_timeout(ms(601)), Ok(()));
    write.commit_reserve = ms(551);
    assert_eq!(
        write.validate_request_timeout(ms(601)),
        Err(WriteError::RequestTimeout)
    );
    write.minimum_request = ms(1500);
    assert_eq!(write.request_timeout_floor(), Ok(ms(1500)));
    assert_eq!(write.full_write_budget(), Ok(ms(1400)));
    assert_eq!(
        write.validate_request_timeout(ms(1500)),
        Err(WriteError::RequestTimeout)
    );
    assert_eq!(write.validate_request_timeout(ms(1501)), Ok(()));
}

#[test]
fn invalid_write_profiles_report_the_first_unusable_field() {
    let mut write = Write {
        acquire_timeout: Duration::ZERO,
        slow_acquire_threshold: Duration::ZERO,
        commit_reserve: Duration::ZERO,
        timeout: Duration::MAX,
        ..Write::default()
    };
    assert_eq!(
        write.request_timeout_floor(),
        Err(WriteError::AcquireTimeout)
    );
    write.acquire_timeout = Duration::from_millis(50);
    assert_eq!(
        write.request_timeout_floor(),
        Err(WriteError::SlowAcquireThreshold)
    );
    write.slow_acquire_threshold = Duration::from_millis(10);
    assert_eq!(
        write.request_timeout_floor(),
        Err(WriteError::CommitReserve)
    );
    write.commit_reserve = Duration::from_millis(550);
    assert_eq!(write.full_write_budget(), Err(WriteError::Timeout));
    assert_eq!(write.request_timeout_floor(), Err(WriteError::Timeout));
    write.timeout = write.commit_reserve;
    assert_eq!(
        write.validate_request_timeout(Duration::from_secs(2)),
        Err(WriteError::Timeout)
    );
}
