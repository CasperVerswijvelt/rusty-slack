//! Pacing across processes: gaps, `Retry-After`, the pace lock, deadlines and the daily budget.

use super::*;

/// Waits until `s` has the `team.info` request: its sender holds the pace lock by then.
async fn requested(s: &MockServer) {
    let wait = async {
        while calls(s, "team.info").await.is_empty() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    };
    let done = tokio::time::timeout(Duration::from_secs(20), wait).await;
    assert!(done.is_ok(), "no request");
}

#[tokio::test]
async fn retry_after_is_honoured_and_persisted_for_every_process() {
    let s = server().await;
    Mock::given(path("/api/team.info"))
        .respond_with(ResponseTemplate::new(429).insert_header("Retry-After", "1"))
        .up_to_n_times(1)
        .mount(&s)
        .await;
    Mock::given(path("/api/team.info"))
        .respond_with(ok(json!({"ok": true})))
        .mount(&s)
        .await;
    let (_tmp, dir) = pace_dir();
    let pacer = || Pacer::new(&dir).with_gap(Duration::ZERO);
    let mut r = runner_with(&s, pacer());
    let start = Instant::now();
    let out = r
        .step(&step(Mode::Read, "team.info", json!({})))
        .await
        .unwrap();
    assert_eq!(out["ok"], true);
    assert!(
        start.elapsed() >= Duration::from_secs(1),
        "Retry-After ignored"
    );
    // The runner's retry went through the pacer: both attempts count against the budget.
    assert_eq!(calls(&s, "team.info").await.len(), 2);
    assert_eq!(pacer().count_today(), 2);

    // A Retry-After beyond 10 s: no retry, recorded, and a second process refuses.
    let s2 = server().await;
    Mock::given(path("/api/team.info"))
        .respond_with(ResponseTemplate::new(429).insert_header("Retry-After", "60"))
        .mount(&s2)
        .await;
    let mut limited = runner_with(&s2, pacer());
    let start = Instant::now();
    let error = api_error(
        limited
            .step(&step(Mode::Read, "team.info", json!({})))
            .await,
    );
    assert_eq!(error, "ratelimited");
    assert!(start.elapsed() < Duration::from_secs(30), "waited");
    assert_eq!(calls(&s2, "team.info").await.len(), 1);
    assert!(Pacer::new(&dir).check().is_err());
    let mut next = runner_with(&s2, pacer());
    let error = api_error(next.step(&step(Mode::Read, "team.info", json!({}))).await);
    assert_eq!(error, "rate_limited_until");
    assert_eq!(calls(&s2, "team.info").await.len(), 1);
}

/// A longer limit another process recorded meanwhile: no wait, no retry, one call.
#[tokio::test]
async fn a_longer_limit_from_another_process_ends_the_call() {
    let s = server().await;
    Mock::given(path("/api/team.info"))
        .respond_with(
            ResponseTemplate::new(429)
                .insert_header("Retry-After", "1")
                .set_delay(Duration::from_secs(2)),
        )
        .mount(&s)
        .await;
    let (_tmp, dir) = pace_dir();
    let mut r = runner_with(&s, Pacer::new(&dir).with_gap(Duration::ZERO));
    // The runner holds the pace lock through the request, so the other process's record
    // lands in the file directly.
    let other = dir.clone();
    let record = async {
        requested(&s).await;
        plant(&other, "limited_until_ms", wall_ms() + 60_000);
    };
    let start = Instant::now();
    let call = step(Mode::Read, "team.info", json!({}));
    let (out, ()) = tokio::join!(r.step(&call), record);
    assert_eq!(api_error(out), "ratelimited");
    assert!(start.elapsed() < Duration::from_secs(30), "waited");
    assert_eq!(calls(&s, "team.info").await.len(), 1);
}

/// A retry wait that would cross the run deadline is not started.
#[tokio::test]
async fn a_retry_never_waits_past_the_deadline() {
    let s = server().await;
    Mock::given(path("/api/team.info"))
        .respond_with(ResponseTemplate::new(429).insert_header("Retry-After", "10"))
        .mount(&s)
        .await;
    let (_tmp, r) = runner(&s);
    let mut r = r.with_run_deadline(Duration::from_secs(9));
    let start = Instant::now();
    let error = api_error(r.step(&step(Mode::Read, "team.info", json!({}))).await);
    assert_eq!(error, "ratelimited");
    assert!(start.elapsed() < Duration::from_secs(5), "waited");
    assert_eq!(calls(&s, "team.info").await.len(), 1);
}

/// `run` starts no step once its deadline has passed.
#[tokio::test]
async fn run_stops_at_its_deadline() {
    let s = server().await;
    Mock::given(path("/api/team.info"))
        .respond_with(ok(json!({"ok": true})).set_delay(Duration::from_secs(3)))
        .mount(&s)
        .await;
    let (_tmp, r) = runner(&s);
    let mut r = r.with_run_deadline(Duration::from_secs(2));
    let steps = vec![step(Mode::Read, "team.info", json!({})); 3];
    let (out, ok) = r.run(&steps).await;
    assert!(!ok);
    assert_eq!(out.len(), 2);
    assert_eq!(out[0]["ok"], true);
    assert_eq!(
        out[1],
        json!({"ok": false, "error": "run_deadline", "step": 1})
    );
    assert_eq!(calls(&s, "team.info").await.len(), 1);
    // What the watchdog prints on a hard stop: every finished step.
    assert_eq!(*r.finished_steps().lock().unwrap(), out);
}

/// Two processes (two pacers on one state directory) share the gap between calls.
#[tokio::test]
async fn calls_are_paced_across_processes() {
    let s = server().await;
    Mock::given(path("/api/team.info"))
        .respond_with(ok(json!({"ok": true})))
        .mount(&s)
        .await;
    let (_tmp, dir) = pace_dir();
    let gap = Duration::from_millis(150);
    let mut a = runner_with(&s, Pacer::new(&dir).with_gap(gap));
    let mut b = runner_with(&s, Pacer::new(&dir).with_gap(gap));
    let start = Instant::now();
    for _ in 0..2 {
        a.step(&step(Mode::Read, "team.info", json!({})))
            .await
            .unwrap();
        b.step(&step(Mode::Read, "team.info", json!({})))
            .await
            .unwrap();
    }
    assert!(
        start.elapsed() >= gap * 3,
        "not paced: {:?}",
        start.elapsed()
    );
}

/// A stamp in the future (the wall clock stepped back) waits one gap, not until the stamp.
#[tokio::test]
async fn future_stamp_is_clamped_to_one_gap() {
    let (_tmp, dir) = pace_dir();
    plant(&dir, "last_call_ms", wall_ms() + 3_600_000);
    let gap = Duration::from_millis(200);
    let pacer = Pacer::new(&dir).with_gap(gap);
    let start = Instant::now();
    drop(pacer.admit(later()).await.unwrap());
    let waited = start.elapsed();
    assert!(waited < Duration::from_secs(30), "waited {waited:?}");
}

/// The admitted call keeps the pace lock until its send is done: another process cannot
/// admit meanwhile, and the two sends are at least one gap apart.
#[tokio::test]
async fn lock_is_held_until_send() {
    let (_tmp, dir) = pace_dir();
    let gap = Duration::from_millis(100);
    let a = Pacer::new(&dir).with_gap(gap);
    let b = Pacer::new(&dir).with_gap(gap);
    let start = Instant::now();
    let guard = a.admit(later()).await.unwrap();
    let a_sent = start.elapsed();
    let second = tokio::spawn(async move {
        let guard = b.admit(later()).await.unwrap();
        (start.elapsed(), guard)
    });
    // A slow send: longer than the gap.
    tokio::time::sleep(gap * 4).await;
    assert!(!second.is_finished(), "admitted while the lock was held");
    let a_done = start.elapsed();
    drop(guard);
    let (b_sent, _guard) = second.await.unwrap();
    assert!(
        b_sent >= a_done,
        "admitted at {b_sent:?}, before {a_done:?}"
    );
    assert!(b_sent - a_sent >= gap, "sends {a_sent:?} and {b_sent:?}");
}

/// The runner keeps the pace lock while its request is in flight: another process admits
/// only after the reply has arrived.
#[tokio::test]
async fn runner_holds_the_lock_until_the_reply() {
    let s = server().await;
    let delay = Duration::from_millis(400);
    Mock::given(path("/api/team.info"))
        .respond_with(ok(json!({"ok": true})).set_delay(delay))
        .mount(&s)
        .await;
    let (_tmp, dir) = pace_dir();
    let mut a = runner_with(&s, Pacer::new(&dir).with_gap(Duration::ZERO));
    let b = Pacer::new(&dir).with_gap(Duration::ZERO);
    let start = Instant::now();
    let first = tokio::spawn(async move {
        a.step(&step(Mode::Read, "team.info", json!({})))
            .await
            .unwrap();
    });
    requested(&s).await;
    let _guard = b.admit(later()).await.unwrap();
    let b_admitted = start.elapsed();
    first.await.unwrap();
    assert_eq!(calls(&s, "team.info").await.len(), 1);
    assert!(
        b_admitted >= delay,
        "admitted at {b_admitted:?}, before the reply"
    );
}

/// Waiting for another process's lock ends at the run deadline with `run_deadline`, not at
/// the watchdog's hard stop.
#[tokio::test]
async fn the_lock_wait_ends_at_the_run_deadline() {
    let s = server().await;
    Mock::given(path("/api/team.info"))
        .respond_with(ok(json!({"ok": true})))
        .mount(&s)
        .await;
    let (_tmp, dir) = pace_dir();
    let held = Pacer::new(&dir)
        .with_gap(Duration::ZERO)
        .admit(later())
        .await
        .unwrap();
    let mut r = runner_with(&s, Pacer::new(&dir).with_gap(Duration::ZERO))
        .with_run_deadline(Duration::from_millis(300));
    let start = Instant::now();
    let (out, ok) = r.run(&[step(Mode::Read, "team.info", json!({}))]).await;
    let waited = start.elapsed();
    drop(held);
    assert!(!ok);
    assert_eq!(
        out,
        vec![json!({"ok": false, "error": "run_deadline", "step": 0})]
    );
    assert!(waited < Duration::from_secs(5), "waited {waited:?}");
    assert!(calls(&s, "team.info").await.is_empty());
}

/// A limit stored far ahead (the wall clock stepped back after a `Retry-After`) refuses calls
/// for at most `MAX_LIMIT`.
#[tokio::test]
async fn a_limit_far_ahead_is_capped() {
    let (_tmp, dir) = pace_dir();
    plant(&dir, "limited_until_ms", wall_ms() + 3_600_000);
    let pacer = Pacer::new(&dir);
    match pacer.check() {
        Err(Failure::Api { error, retry_after }) => {
            assert_eq!(error, "rate_limited_until");
            assert_eq!(retry_after, Some(MAX_LIMIT.as_secs()));
        }
        other => panic!("expected a limit, got {other:?}"),
    }
    let wait = pacer.limited(Duration::from_secs(5));
    assert!(wait <= MAX_LIMIT + Duration::from_millis(5), "{wait:?}");
}

/// A forward clock step makes the shared stamp look old; the process's own last call still
/// holds the gap.
#[tokio::test]
async fn own_gap_holds_after_a_forward_clock_step() {
    let (_tmp, dir) = pace_dir();
    let gap = Duration::from_millis(200);
    let pacer = Pacer::new(&dir).with_gap(gap);
    drop(pacer.admit(later()).await.unwrap());
    let first = Instant::now();
    plant(&dir, "last_call_ms", wall_ms() - 3_600_000);
    drop(pacer.clone().admit(later()).await.unwrap());
    let apart = first.elapsed();
    assert!(
        apart >= gap - Duration::from_millis(2),
        "calls {apart:?} apart"
    );
}

/// The stored call time never lies before the call: a time rounded down to the millisecond
/// lets the next process start up to 1 ms early, so two calls land under the gap.
#[tokio::test]
async fn the_stamped_call_time_is_not_before_the_call() {
    let (_tmp, dir) = pace_dir();
    let pacer = Pacer::new(&dir).with_gap(Duration::ZERO);
    let micros = || {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_micros() as u64
    };
    for _ in 0..50 {
        let before = micros();
        drop(pacer.admit(later()).await.unwrap());
        let state: Value =
            serde_json::from_slice(&std::fs::read(dir.join("pace.json")).unwrap()).unwrap();
        let stamp = state["last_call_ms"].as_u64().unwrap() * 1000;
        assert!(stamp >= before, "stamp {stamp} before the call at {before}");
    }
}

#[tokio::test]
async fn the_daily_budget_is_shared_and_enforced() {
    let s = server().await;
    Mock::given(path("/api/team.info"))
        .respond_with(ok(json!({"ok": true})))
        .mount(&s)
        .await;
    let (_tmp, dir) = pace_dir();
    let pacer = || Pacer::new(&dir).with_gap(Duration::ZERO).with_budget(3);
    let mut a = runner_with(&s, pacer());
    let mut b = runner_with(&s, pacer());
    for use_a in [true, false, true] {
        let r = if use_a { &mut a } else { &mut b };
        r.step(&step(Mode::Read, "team.info", json!({})))
            .await
            .unwrap();
    }
    assert_eq!(pacer().count_today(), 3);
    let error = api_error(b.step(&step(Mode::Read, "team.info", json!({}))).await);
    assert_eq!(error, "daily_budget_spent");
    assert!(pacer().check().is_err());
    assert_eq!(calls(&s, "team.info").await.len(), 3);
}
