# Steady tests

Goal: no app or core test depends on how fast the core thread, the disk or the machine is, and it stays that way.
Out of scope: retries, longer limits, skipped tests, fixed sleeps, the slow run in the normal gate or on every push.

## Design

**Idle barrier** (`test-support` only). Core runs on a current-thread tokio runtime. Its builder gets an
`on_thread_park` hook: that hook runs only when no task is ready. `Core::settle_for_test()` (name free) sends a ticket through
the normal command channel, so it sits behind every command sent before it. Handling it marks the ticket pending. The next
park with no counted blocking work open completes it and wakes the caller through a condvar.
So "done" means: every earlier command is handled, every task it spawned has ended or waits on a timer or a socket, and every
view is published. No count per spawn is needed. Blocking work (`spawn_blocking`, the PDF and custom emoji
threads) is counted by one small guard in one place, a no-op without `test-support`.
Timers (debounce, demo `lag`, held calls) count as quiet on purpose: a test about them waits on its own condition.

**App `settle`**: for every core: barrier, then take the view the way the window does (`wake_refresh` in `rt.update`), only when core's
`Arc` changed since the last take, so `edit_view` and `publish_view` fakes stay. Then the frames as now. If a frame sent
a command, go round again, a bounded number of times, and fail loudly at the bound.

**Slow core** (`test-support` only): a process-wide delay, a `std::thread::sleep` before each handled command and before each
published view, outside locks. Set by the test support from `RUSTY_SLACK_TEST_SLOW_MS`. The shipped app never reads it.
The support wait limits grow only when that variable is set.

## Corrections from the plan review (these win over the design above)

1. The blocking guard is held by the awaiting future across the `.await` and its publish, not inside the blocking closure.
   One `counted(future)` wrapper at every site: `spawn_blocking`, `tokio::fs`, `JoinSet::spawn_blocking`.
2. The PDF thread lives as long as the viewer: count each request until its answer is published, not the thread.
3. Tickets never hang: `wait_without_session` and `refuse_queued` complete them at once, a failed send or an ended core thread is
   done, and the caller has a loud time limit.
4. Fakes stay: a per-workspace `faked` flag set by `edit_view` and `publish_view`. `settle` skips the take there until an explicit
   `wake_refresh` or `wait`.
5. The trigger for a take is a count of `on_change` calls per core, not the `Arc`. Frames that sent something are seen by a test-only
   counter in `Core::send` that leaves tickets out.
6. `HELD` becomes a watch, so work that is released runs at once instead of at the next 10 ms poll.
7. `settle_frames` keeps the old behaviour (frames only) for tests about in-between states. A general hold before command handling joins
   `set_demo_hold`, which only covers `lag()`.
8. At most five rounds, the panic names the last commands. The full second of frames runs only in the last round.
9. The slow publish sleep is at the start of `Ctx::publish`, before the lock, not in `Shared::republish`. Core reads the variable once,
   under `test-support`.
10. Core tests with `start_paused` run core on the test's own runtime with virtual time: their settle already waits for idle, leave them.
    Task 4 covers cores on their own thread and the plain `#[tokio::test]` ones.

## Tasks

- [x] 1. Barrier, app `settle`, slow core seam. Model: opus (concurrency). Tests: a command sent before the barrier has its view
  published when it returns; work in `spawn_blocking` is included; a held call does not block it; with a slow core
  `settle` still shows the answer. Acceptance: app and core suites green at normal speed.
- [ ] 2. App bug behind `composer/enter.rs:80`. After Send in New message, core publishes the outcome before the new conversation is
  selected; the later view then drops a New message page opened in between, with its text. Fix it at the cause, pin it with a forced order.
- [ ] 3. App suite with 50 and 300 ms: list and fix every failure. Tests about in-between states hold core explicitly.
- [ ] Land 1 to 3 (review, gate, CI on the branch).
- [ ] 4. Core tests: the `settle` helpers that sleep a fixed time use the barrier or wait on a condition; suite with 50 and 300 ms.
- [ ] 5. Clock sweep: minute, hour, midnight, month and year change.
- [ ] 6. Keep it so: rule test, documented command, `workflow_dispatch` input for the slow run.
- [ ] Land 4 to 6, delete this file.

## Rulings and defaults

- A test that fails only because the delays add up past a support limit is not a finding: the limit scales with the delay.
- New follow-up work goes to one GitHub issue each.
