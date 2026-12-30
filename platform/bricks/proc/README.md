# Process lifetime

Use `proc::run` once at the process boundary. Give it a startup deadline,
the maximum number of autonomous users, drain and cleanup durations, and a
future yielding the Tokio instant of the stop signal. The runner supplies
the signal source and maps failure to a nonzero process exit. Await `run`
through shutdown. Dropping it withdraws admission and skips asynchronous
cleanup.

## Preparation

The async preparation closure borrows `&mut Scope`. Register `on_close`
as soon as a resource opens, before the next await. Run required checks
under the same startup deadline. Return the prepared state to the serving
closure. Only that closure gets an `Admission` handle. It can also run a
one-shot command and return when finished.

Preparation must tolerate cancellation at an await. A stop already
received prevents preparation. A ready startup failure takes precedence
over concurrent cancellation. Late success cannot open admission. A stop
observed before the first serving poll skips the serving closure, including
one-shot commands. Panic recovery requires unwinding and the executable
must install its own safe panic hook. The failure report keeps typed causes
for the caller and redacts their payloads in debug output.

## Work and withdrawal

- Use `Admission::spawn` for work that must outlive its waiter. Move the
  work into the future and use a reply channel when needed. A slot covers
  the entire task, including its time waiting to run. `Full` and `Stopped`
  both refuse the work before spawning. Saturation leaves `is_open()` true.
  The task owns reporting uncertain outcomes even if the reply is lost.
- On a stop signal, a user panic or serving completion, the owner closes
  admission and wakes `stopping()` waiters. The transport must withdraw
  readiness and finish its admitted callers under the same drain deadline.
  Use `ServeError::DrainTimeout` when handlers might still be running.
  `ServeError::Failed` means transport users have finished.
- For an existing worker started during preparation, get
  `scope.stopping()` before spawning and register its join with
  `scope.on_drain`. Each external task must own its client handles, for
  example through `Arc`. A timed out join can leave the task running.
  Return `Shutdown::DrainFailed` if completion cannot be confirmed.
  Registration ends with preparation.

## Shutdown and recovery

The transport, admitted users and registered drains share one deadline.
When a signal initiates shutdown, the drain budget starts at the supplied
signal instant, including during preparation.
Drains run in registration order. Only confirmed drain permits cleanup.
Cleanup gets a separate budget even on partial startup. Every close runs
in reverse acquisition order with the same absolute cleanup deadline.
Return `CleanupFailed` only for a completed release that failed. It allows
the remaining releases to run. Propagate a nested shutdown error unchanged.
An unfinished drain takes priority over cleanup failure or a simultaneous
cleanup timeout.

Inspect both `Failure::cause` and `Failure::shutdown`. On an unconfirmed
drain, cleanup panic or timeout, the owner stops releasing dependencies.
Admitted tasks keep the registered resources alive through their last use.
Exit without resuming cleanup. Reconcile uncertain work using persistent
evidence and the original operation identity. Configure the supervisor to
allow time for drain, cleanup and runtime exit. Deadlines require a
runnable Tokio runtime and cooperative futures.

## Operation budgets

`budget::operation_deadline` takes the earlier of a local cap and the
parent deadline less 50 ms for its caller. Use
`operation_deadline_with_reserve` for a different explicit reserve.
A missing parent applies only the cap. A missing result means skip
dispatch. Pass the resulting instant to the operation.

Validate a `budget::Write` against the request timeout before opening
resources. The default profile allows 1,350 ms for an operation, 50 ms
for acquisition, a 10 ms slow acquisition threshold and 550 ms for commit.
A request must leave positive work time beyond both the minimum request
and the commit plus caller reserve. The default requires more than 600 ms.
Transaction supervision and the decision to retry belong to the write
owner.

Run `cargo test --locked -p proc` for the public contracts.
