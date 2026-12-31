use std::{future::pending, mem::DropGuard, sync::Arc, time::Duration};

use proc::{Cause, Limits, Rejected, ServeError, Shutdown, run};
use tokio::{
    sync::oneshot,
    time::{Instant, sleep},
};

fn limits() -> Limits {
    Limits {
        startup: Instant::now() + Duration::from_secs(5),
        drain: Duration::from_secs(3),
        cleanup: Duration::from_secs(2),
        max_users: 2,
    }
}

#[tokio::test(start_paused = true)]
async fn cancellation_during_partial_startup_unwinds_in_reverse_with_a_fresh_budget() {
    let (cancel, receive) = oneshot::channel();
    let (first, closed) = oneshot::channel();
    let (second, mut prior) = oneshot::channel();
    let start = Instant::now();
    let failure = run(
        limits(),
        async { receive.await.unwrap() },
        async move |scope| {
            scope.on_close(move |deadline| async move {
                first.send((deadline, prior.try_recv())).unwrap();
                Ok(())
            });
            scope.on_close(move |deadline| async move {
                sleep(Duration::from_secs(1)).await;
                second.send(deadline).unwrap();
                Err(Shutdown::CleanupFailed)
            });
            sleep(Duration::from_secs(4)).await;
            cancel.send(start).unwrap();
            pending::<Result<(), ()>>().await
        },
        |_, _| async { panic!("serving during startup cancellation") },
    )
    .await
    .unwrap_err();

    let deadline = start + Duration::from_secs(6);
    assert_eq!(closed.await.unwrap(), (deadline, Ok(deadline)));
    assert_eq!(failure.cause, Some(Cause::Cancelled));
    assert_eq!(failure.shutdown, Some(Shutdown::CleanupFailed));
}

#[tokio::test(start_paused = true)]
async fn a_delayed_stop_during_preparation_keeps_the_original_drain_deadline() {
    let at = Instant::now();
    let (observed, join) = oneshot::channel();
    let failure = run(
        limits(),
        async {
            sleep(Duration::from_secs(2)).await;
            at
        },
        async move |scope| {
            let stopping = scope.stopping();
            scope.on_drain(move |deadline| async move {
                observed.send((stopping.await, deadline)).unwrap();
                sleep(Duration::from_secs(2)).await;
                Ok(())
            });
            pending::<Result<(), ()>>().await
        },
        |_, _| async { panic!("served during cancellation") },
    )
    .await
    .unwrap_err();
    assert_eq!(join.await.unwrap(), (at, at + Duration::from_secs(3)));
    assert_eq!(failure.cause, Some(Cause::Cancelled));
    assert_eq!(failure.shutdown, Some(Shutdown::DrainTimeout));
}

#[tokio::test(start_paused = true)]
async fn stop_before_the_first_serving_poll_skips_the_one_shot_command() {
    let (signal, stop) = oneshot::channel();
    let (close, closed) = oneshot::channel();
    let start = Instant::now();
    let failure = run(
        limits(),
        async {
            let at = stop.await.unwrap();
            tokio::task::yield_now().await;
            at
        },
        async move |scope| {
            scope.on_close(move |_| async move {
                close.send(()).unwrap();
                Ok(())
            });
            sleep(Duration::from_secs(4)).await;
            signal.send(start).unwrap();
            Ok::<_, ()>(())
        },
        |_, _| -> std::future::Ready<_> { panic!("started a command after withdrawal") },
    )
    .await
    .unwrap_err();
    assert_eq!(failure.cause, Some(Cause::Cancelled));
    assert_eq!(failure.shutdown, None);
    closed.await.unwrap();
}

#[tokio::test(start_paused = true)]
async fn withdraws_before_drain_and_waits_for_the_last_user_after_the_waiter_leaves() {
    let (signal, stop) = oneshot::channel();
    let (reply, waiter) = oneshot::channel::<()>();
    let (release, released) = oneshot::channel::<()>();
    let (last, mut done) = oneshot::channel();
    let (close, closed) = oneshot::channel();
    let start = Instant::now();
    run(
        limits(),
        async { stop.await.unwrap() },
        async move |scope| {
            scope.on_close(move |_| async move {
                close.send(done.try_recv()).unwrap();
                Ok(())
            });
            Ok::<_, ()>(())
        },
        move |(), work| async move {
            assert!(work.is_open());
            work.spawn(async move {
                released.await.unwrap();
                sleep(Duration::from_secs(2)).await;
                assert!(reply.send(()).is_err());
                last.send(Instant::now()).unwrap();
            })
            .unwrap();
            let other = work.clone();
            work.spawn(async move {
                assert_eq!(other.stopping().await, start);
                release.send(()).unwrap();
            })
            .unwrap();
            drop(waiter);
            assert_eq!(work.spawn(async {}), Err(Rejected::Full));
            assert!(work.is_open());
            signal.send(start).unwrap();
            assert_eq!(work.stopping().await, start);
            assert!(!work.is_open());
            assert_eq!(work.spawn(async {}), Err(Rejected::Stopped));
            Ok(())
        },
    )
    .await
    .unwrap();
    assert_eq!(closed.await.unwrap(), Ok(start + Duration::from_secs(2)));
}

#[tokio::test(start_paused = true)]
async fn stuck_user_keeps_the_dependency_alive_and_cannot_restart_cleanup() {
    let owner = Arc::new(());
    let dependency = Arc::downgrade(&owner);
    let (release, wait) = oneshot::channel::<()>();
    let (ack, done) = oneshot::channel();
    let (close, mut closed) = oneshot::channel();
    let start = Instant::now();
    let failure = run(
        limits(),
        pending(),
        async move |scope| {
            scope.on_close(move |_| async move {
                drop(owner);
                close.send(()).unwrap();
                Ok(())
            });
            Ok(())
        },
        move |(), work| async move {
            work.spawn(async move {
                wait.await.unwrap();
                ack.send(()).unwrap();
            })
            .unwrap();
            Err(ServeError::FailedWithHandlersDrained("listener error"))
        },
    )
    .await
    .unwrap_err();
    assert_eq!(Instant::now(), start + Duration::from_secs(3));
    assert_eq!(failure.cause, Some(Cause::Running("listener error")));
    assert_eq!(failure.shutdown, Some(Shutdown::DrainTimeout));
    assert!(dependency.upgrade().is_some());
    release.send(()).unwrap();
    done.await.unwrap();
    assert!(dependency.upgrade().is_none());
    assert_eq!(closed.try_recv(), Err(oneshot::error::TryRecvError::Closed));
}

#[tokio::test(start_paused = true)]
async fn cancellation_and_cleanup_do_not_replace_a_startup_refusal() {
    let (signal, stop) = oneshot::channel();
    let (close, closed) = oneshot::channel();
    let start = Instant::now();
    let failure = run(
        limits(),
        async { stop.await.unwrap() },
        async move |scope| {
            let stopping = scope.stopping();
            let worker = tokio::spawn(async move {
                let at = stopping.await;
                sleep(Duration::from_secs(1)).await;
                at
            });
            let (drained, mut drain) = oneshot::channel();
            scope.on_close(move |_| async move {
                close.send(drain.try_recv()).unwrap();
                Err(Shutdown::CleanupFailed)
            });
            scope.on_drain(move |deadline| async move {
                drained.send((worker.await.unwrap(), deadline)).unwrap();
                Ok(())
            });
            signal.send(start).unwrap();
            Err::<(), _>("private startup cause")
        },
        |_, _| async { panic!("served after failed setup") },
    )
    .await
    .unwrap_err();
    assert_eq!(
        closed.await.unwrap(),
        Ok((start, start + Duration::from_secs(3)))
    );
    assert_eq!(failure.cause, Some(Cause::Startup("private startup cause")));
    assert_eq!(failure.shutdown, Some(Shutdown::CleanupFailed));
    assert!(!format!("{failure:?}").contains("private"));
    assert!(!format!("{:?}", failure.cause).contains("private"));
}

#[tokio::test(start_paused = true)]
async fn a_ready_startup_error_survives_simultaneous_cancellation() {
    let at = Instant::now() + Duration::from_secs(1);
    let failure = run(
        limits(),
        async {
            tokio::time::sleep_until(at).await;
            at
        },
        async |_| {
            tokio::time::sleep_until(at).await;
            Err::<(), _>("access denied")
        },
        |_, _| async { panic!("served after failed setup") },
    )
    .await
    .unwrap_err();
    assert_eq!(failure.cause, Some(Cause::Startup("access denied")));
}

#[tokio::test(start_paused = true)]
async fn successful_preparation_at_the_deadline_honors_stop_before_timeout() {
    for (stop_delay, expected) in [
        (Duration::ZERO, Cause::Cancelled),
        (Duration::from_secs(1), Cause::StartupTimeout),
    ] {
        let limits = limits();
        let at = limits.startup;
        let (close, mut closed) = oneshot::channel();
        let failure = run(
            limits,
            async {
                let stop = at + stop_delay;
                tokio::time::sleep_until(stop).await;
                stop
            },
            async |scope| {
                tokio::time::sleep_until(at).await;
                scope.on_close(move |_| async move {
                    close.send(()).unwrap();
                    Ok(())
                });
                Ok::<_, ()>(())
            },
            |_, _| async { panic!("served after startup deadline") },
        )
        .await
        .unwrap_err();
        assert_eq!(failure.cause, Some(expected));
        assert_eq!(failure.shutdown, None);
        assert_eq!(closed.try_recv(), Ok(()));
    }
}

#[tokio::test(start_paused = true)]
async fn transport_timeout_skips_resource_cleanup_even_when_the_clock_has_time() {
    let (close, closed) = oneshot::channel();
    let failure = run(
        limits(),
        pending(),
        async move |scope| {
            scope.on_close(move |_| async move {
                close.send(()).unwrap();
                Ok(())
            });
            Ok(())
        },
        |_, _| async { Err(ServeError::DrainTimeout("transport")) },
    )
    .await
    .unwrap_err();
    assert_eq!(failure.cause, Some(Cause::Running("transport")));
    assert_eq!(failure.shutdown, Some(Shutdown::DrainTimeout));
    assert!(closed.await.is_err());
}

#[tokio::test(start_paused = true)]
async fn nested_drain_timeout_at_the_cleanup_deadline_wins_over_release_errors() {
    let (release, wait) = oneshot::channel::<()>();
    let (ack, done) = oneshot::channel();
    let (close, closed) = oneshot::channel();
    let (failed, mut prior) = oneshot::channel();
    let start = Instant::now();
    let failure = run(
        limits(),
        pending(),
        async move |scope| {
            scope.on_close(move |_| async move {
                close.send(()).unwrap();
                Ok(())
            });
            scope.on_close(move |deadline| async move {
                assert_eq!(prior.try_recv(), Ok(deadline));
                let child = Limits {
                    drain: deadline - Instant::now(),
                    ..limits()
                };
                let failure = run(
                    child,
                    pending(),
                    async |_| Ok::<_, ()>(()),
                    move |_, work| async move {
                        work.spawn(async move {
                            wait.await.unwrap();
                            ack.send(()).unwrap();
                        })
                        .unwrap();
                        Ok(())
                    },
                )
                .await
                .unwrap_err();
                Err(failure.shutdown.unwrap())
            });
            scope.on_close(move |deadline| async move {
                failed.send(deadline).unwrap();
                Err(Shutdown::CleanupFailed)
            });
            Err::<(), _>("startup")
        },
        |_, _| async { panic!("served after failed setup") },
    )
    .await
    .unwrap_err();
    assert_eq!(failure.cause, Some(Cause::Startup("startup")));
    assert_eq!(failure.shutdown, Some(Shutdown::DrainTimeout));
    assert_eq!(Instant::now(), start + Duration::from_secs(2));
    release.send(()).unwrap();
    done.await.unwrap();
    assert!(closed.await.is_err());
}

#[tokio::test(start_paused = true)]
async fn failed_drain_at_the_deadline_takes_priority_over_timeout() {
    let (release, released) = oneshot::channel();
    let failure = run(
        limits(),
        pending(),
        async move |scope| {
            scope.on_close(move |_| async move {
                release.send(()).unwrap();
                Ok(())
            });
            scope.on_drain(|deadline| async move {
                tokio::time::sleep_until(deadline).await;
                Err(Shutdown::DrainFailed)
            });
            Ok::<_, ()>(())
        },
        |_, _| async { Ok(()) },
    )
    .await
    .unwrap_err();
    assert_eq!(failure.cause, None);
    assert_eq!(failure.shutdown, Some(Shutdown::DrainFailed));
    assert!(released.await.is_err());
}

#[tokio::test(start_paused = true)]
async fn blocked_cleanup_and_late_errors_end_the_shared_budget() {
    for late_error in [false, true] {
        let (close, closed) = oneshot::channel();
        let start = Instant::now();
        let failure = run(
            limits(),
            pending(),
            async move |scope| {
                scope.on_close(move |_| async move {
                    close.send(()).unwrap();
                    Ok(())
                });
                scope.on_close(move |deadline| async move {
                    if late_error {
                        tokio::time::sleep_until(deadline).await;
                        Err(Shutdown::CleanupFailed)
                    } else {
                        pending().await
                    }
                });
                scope.on_close(|_| async {
                    sleep(Duration::from_secs(1)).await;
                    Ok(())
                });
                Ok::<_, ()>(())
            },
            |_, _| async { Ok(()) },
        )
        .await
        .unwrap_err();
        assert_eq!(failure.cause, None);
        assert_eq!(failure.shutdown, Some(Shutdown::CleanupTimeout));
        assert_eq!(Instant::now(), start + Duration::from_secs(2));
        assert!(closed.await.is_err());
    }
}

#[tokio::test(start_paused = true)]
async fn timing_out_an_external_join_leaves_its_client_open_until_the_task_exits() {
    let (release, wait) = oneshot::channel::<()>();
    let (close, closed) = oneshot::channel();
    let (destroy, mut destroyed) = oneshot::channel();
    let client = Arc::new(DropGuard::new(destroy, |notify| notify.send(()).unwrap()));
    let start = Instant::now();
    let failure = run(
        limits(),
        pending(),
        async move |scope| {
            let worker_client = client.clone();
            scope.on_close(move |_| async move {
                close.send(()).unwrap();
                drop(client);
                Ok(())
            });
            let worker = tokio::spawn(async move {
                wait.await.unwrap();
                drop(worker_client);
            });
            scope.on_drain(move |_| async move { worker.await.map_err(|_| Shutdown::DrainFailed) });
            Err::<(), _>("startup")
        },
        |_, _| async { panic!("served after failed setup") },
    )
    .await
    .unwrap_err();
    assert_eq!(failure.cause, Some(Cause::Startup("startup")));
    assert_eq!(failure.shutdown, Some(Shutdown::DrainTimeout));
    assert_eq!(Instant::now(), start + Duration::from_secs(3));
    assert!(closed.await.is_err());
    assert_eq!(
        destroyed.try_recv(),
        Err(oneshot::error::TryRecvError::Empty)
    );
    release.send(()).unwrap();
    destroyed.await.unwrap();
}

#[tokio::test(start_paused = true)]
async fn invalid_limits_and_preexisting_cancellation_prevent_preparation() {
    let defaults = limits();
    for (limits, expected) in [
        (
            Limits {
                max_users: 0,
                ..defaults
            },
            Cause::InvalidLimits,
        ),
        (
            Limits {
                max_users: usize::MAX,
                ..defaults
            },
            Cause::InvalidLimits,
        ),
        (
            Limits {
                drain: Duration::ZERO,
                ..defaults
            },
            Cause::InvalidLimits,
        ),
        (
            Limits {
                cleanup: Duration::ZERO,
                ..defaults
            },
            Cause::InvalidLimits,
        ),
        (
            Limits {
                cleanup: Duration::MAX,
                ..defaults
            },
            Cause::InvalidLimits,
        ),
        (defaults, Cause::Cancelled),
        (
            Limits {
                startup: Instant::now(),
                ..defaults
            },
            Cause::Cancelled,
        ),
    ] {
        let failure = run(
            limits,
            async { Instant::now() },
            async |_| -> Result<(), ()> { panic!("prepared resources") },
            |_, _| async { panic!("served") },
        )
        .await
        .unwrap_err();
        assert_eq!(failure.cause, Some(expected));
        assert_eq!(failure.shutdown, None);
    }
}

#[tokio::test(start_paused = true)]
async fn failed_and_expired_preparation_unwind_without_admission() {
    for expected in [
        Cause::StartupTimeout,
        Cause::StartupPanicked,
        Cause::Cancelled,
    ] {
        let (close, closed) = oneshot::channel();
        let (signal, stop) = oneshot::channel();
        let failure = run(
            limits(),
            async { stop.await.unwrap() },
            async |scope| {
                scope.on_close(move |_| async move {
                    close.send(()).unwrap();
                    Ok(())
                });
                match expected {
                    Cause::StartupTimeout => pending().await,
                    Cause::StartupPanicked => panic!("preparation"),
                    Cause::Cancelled => signal.send(Instant::now()).unwrap(),
                    _ => unreachable!(),
                }
                Ok::<_, ()>(())
            },
            |_, _| async { panic!("served") },
        )
        .await
        .unwrap_err();
        assert_eq!(failure.cause, Some(expected));
        assert_eq!(failure.shutdown, None);
        closed.await.unwrap();
    }
}

#[tokio::test(start_paused = true)]
async fn autonomous_panic_triggers_withdrawal_and_failure() {
    let failure = run(
        limits(),
        pending(),
        async |_| Ok::<_, ()>(()),
        |_, work| async move {
            work.spawn(async { panic!("user") }).unwrap();
            work.stopping().await;
            Ok(())
        },
    )
    .await
    .unwrap_err();
    assert_eq!(failure.cause, Some(Cause::UserFailed));
    assert_eq!(failure.shutdown, None);
}

#[tokio::test(start_paused = true)]
async fn an_unconfirmed_drain_or_panicked_release_cannot_close_a_parent_client() {
    for expected in [Shutdown::DrainFailed, Shutdown::CleanupPanicked] {
        let (close, closed) = oneshot::channel();
        let failure = run(
            limits(),
            pending(),
            async |scope| {
                scope.on_close(move |_| async move {
                    close.send(()).unwrap();
                    Ok(())
                });
                if expected == Shutdown::DrainFailed {
                    scope.on_drain(|_| async { Err(Shutdown::DrainFailed) });
                } else {
                    scope.on_close(|_| async { panic!("release") });
                }
                Ok::<_, ()>(())
            },
            |_, _| async { Ok(()) },
        )
        .await
        .unwrap_err();
        assert_eq!(failure.shutdown, Some(expected));
        assert!(closed.await.is_err());
    }
}

#[tokio::test(start_paused = true)]
async fn dropping_the_owner_withdraws_admission_without_claiming_cleanup() {
    let (active, started) = oneshot::channel();
    let (close, closed) = oneshot::channel();
    let owner = tokio::spawn(run(
        limits(),
        pending(),
        async move |scope| {
            scope.on_close(move |_| async move {
                close.send(()).unwrap();
                Ok(())
            });
            Ok::<_, ()>(())
        },
        move |_, work| async move {
            assert!(active.send(work).is_ok());
            pending().await
        },
    ));
    let work = started.await.unwrap();
    assert!(work.is_open());
    owner.abort();
    assert!(owner.await.unwrap_err().is_cancelled());
    work.stopping().await;
    assert_eq!(work.spawn(async {}), Err(Rejected::Stopped));
    assert!(closed.await.is_err());
}
