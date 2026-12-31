//! Catch-up after a reconnect under a rate limit: stays connected, retries once (D6).

use crate::realtime_support::*;

fn count(calls: &Mutex<Vec<String>>, name: &str) -> usize {
    calls.lock().unwrap().iter().filter(|c| *c == name).count()
}

#[tokio::test(start_paused = true)]
async fn rate_limited_catch_up_stays_connected_and_retries() {
    let (f, gw) = fake();
    let (calls, limits, counts_now) = (f.calls.clone(), f.counts_limits.clone(), f.counts.clone());
    let r = start(f, gw).await;
    let count = || {
        calls
            .lock()
            .unwrap()
            .iter()
            .filter(|c| *c == "counts")
            .count()
    };
    // Limited once: still connected, the whole catch-up again after Retry-After.
    *limits.lock().unwrap() = vec![Duration::from_secs(30)];
    *counts_now.lock().unwrap() = counts(&[("C2", true, 4, E, B)]);
    calls.lock().unwrap().clear();
    reconnect(&r).await;
    r.settle().await;
    assert_eq!(count(), 1);
    assert_eq!(r.core.view().status, Status::Ready);
    tokio::time::sleep(Duration::from_secs(29)).await;
    assert_eq!(count(), 1);
    let v = r.until(|v| row(v, "C2").mentions == 4).await;
    assert_eq!(count(), 2);
    assert_eq!(v.status, Status::Ready);
    // Limited twice: stays connected and gives up quietly.
    *limits.lock().unwrap() = vec![Duration::from_secs(30); 2];
    calls.lock().unwrap().clear();
    reconnect(&r).await;
    tokio::time::sleep(Duration::from_secs(120)).await;
    assert_eq!(count(), 2);
    let v = r.core.view();
    assert_eq!(v.status, Status::Ready);
    assert!(!v.connecting_banner);
    // A reconnect cancels a pending retry: its own catch-up is the only one.
    *limits.lock().unwrap() = vec![Duration::from_secs(30)];
    calls.lock().unwrap().clear();
    reconnect(&r).await;
    r.settle().await;
    reconnect(&r).await;
    tokio::time::sleep(Duration::from_secs(120)).await;
    assert_eq!(count(), 2);
    assert_eq!(r.core.view().status, Status::Ready);
}

#[tokio::test(start_paused = true)]
async fn rate_limited_history_in_catch_up_stays_connected_and_retries() {
    let (f, gw) = fake();
    let (calls, limits, history) = (f.calls.clone(), f.history_limits.clone(), f.history.clone());
    let r = start(f, gw).await;
    r.open("C1", 2).await;
    history.lock().unwrap().insert(
        "C1".into(),
        page(
            &[(A, "U1", "one"), (B, "U2", "two"), (C, "U1", "three")],
            false,
        ),
    );
    *limits.lock().unwrap() = vec![Duration::from_secs(90)];
    calls.lock().unwrap().clear();
    reconnect(&r).await;
    r.settle().await;
    assert_eq!(count(&calls, "history C1"), 1);
    let v = r.core.view();
    assert_eq!(v.status, Status::Ready, "connected, not offline");
    assert_eq!(v.messages.len(), 2);
    tokio::time::sleep(Duration::from_secs(89)).await;
    assert_eq!(count(&calls, "counts"), 1);
    let v = r.until(|v| v.messages.len() == 3).await;
    assert_eq!(count(&calls, "counts"), 2, "the whole catch-up again");
    assert_eq!(v.status, Status::Ready);
    // Limited twice: stays connected and gives up quietly.
    *limits.lock().unwrap() = vec![Duration::from_secs(90); 2];
    calls.lock().unwrap().clear();
    reconnect(&r).await;
    tokio::time::sleep(Duration::from_secs(300)).await;
    assert_eq!(count(&calls, "history C1"), 2);
    assert_eq!(r.core.view().status, Status::Ready);
}

#[tokio::test(start_paused = true)]
async fn rate_limited_thread_in_catch_up_stays_connected() {
    let (f, gw) = fake();
    f.threads.lock().unwrap().insert(
        A.into(),
        thread_page((A, "one"), &[("1700000150.000100", "r1")]),
    );
    let (calls, limits, threads) = (f.calls.clone(), f.replies_limits.clone(), f.threads.clone());
    let r = start(f, gw).await;
    r.open("C1", 2).await;
    r.send(Command::OpenThread {
        channel: "C1".into(),
        ts: A.into(),
    });
    r.until(|v| v.thread.as_ref().is_some_and(|t| t.rows.len() == 2))
        .await;
    threads.lock().unwrap().insert(
        A.into(),
        thread_page((A, "one"), &[("1700000150.000100", "r1"), (C, "r2")]),
    );
    *limits.lock().unwrap() = vec![Duration::from_secs(90)];
    calls.lock().unwrap().clear();
    reconnect(&r).await;
    r.settle().await;
    let replies = format!("replies C1 {A}");
    assert_eq!(count(&calls, &replies), 1);
    assert_eq!(
        r.core.view().status,
        Status::Ready,
        "connected, not offline"
    );
    tokio::time::sleep(Duration::from_secs(89)).await;
    assert_eq!(count(&calls, &replies), 1);
    let v = r
        .until(|v| v.thread.as_ref().is_some_and(|t| t.rows.len() == 3))
        .await;
    assert_eq!(count(&calls, &replies), 2);
    assert_eq!(v.status, Status::Ready);
}

#[tokio::test(start_paused = true)]
async fn a_thread_gone_by_the_catch_up_says_so_without_an_error_banner() {
    let (f, gw) = fake();
    f.threads.lock().unwrap().insert(
        A.into(),
        thread_page((A, "one"), &[("1700000150.000100", "r1")]),
    );
    let gone = f.replies_gone.clone();
    let r = start(f, gw).await;
    r.open("C1", 2).await;
    r.send(Command::OpenThread {
        channel: "C1".into(),
        ts: A.into(),
    });
    r.until(|v| v.thread.as_ref().is_some_and(|t| t.rows.len() == 2))
        .await;
    gone.store(true, Ordering::SeqCst);
    reconnect(&r).await;
    let v = r.until(|v| v.toast.is_some()).await;
    r.settle().await;
    assert_eq!(
        v.toast.as_ref().unwrap().text,
        "Couldn't find that message. It may be deleted."
    );
    assert_eq!(r.core.view().status, Status::Ready);
}

#[tokio::test(start_paused = true)]
async fn rate_limited_sync_in_catch_up_retries() {
    let (f, gw) = fake();
    let (calls, limits) = (f.calls.clone(), f.boot_limits.clone());
    let r = start(f, gw).await;
    r.open("C1", 2).await;
    // A failed sync: the catch-up's refetch syncs again.
    *limits.lock().unwrap() = vec![Duration::from_secs(1)];
    r.send(Command::Refresh);
    r.until(|v| v.status == Status::Offline).await;
    *limits.lock().unwrap() = vec![Duration::from_secs(90)];
    calls.lock().unwrap().clear();
    reconnect(&r).await;
    r.settle().await;
    assert_eq!(count(&calls, "boot"), 1);
    tokio::time::sleep(Duration::from_secs(89)).await;
    assert_eq!(count(&calls, "boot"), 1);
    r.until(|v| v.status == Status::Ready).await;
    assert_eq!(count(&calls, "boot"), 2, "the whole catch-up again");
}

/// Lets one held call go.
fn one(gate: &Gate) {
    gate.lock().unwrap().as_ref().unwrap().add_permits(1);
}

/// An opened conversation's own fetch fails while the catch-up's is in flight, and that one is
/// rate limited twice: nothing is on its way, so nothing waits.
#[tokio::test(start_paused = true)]
async fn a_history_that_only_rate_limits_after_a_failure_ends_the_wait() {
    let (f, gw) = fake();
    let (calls, limits, fails, gate) = (
        f.calls.clone(),
        f.history_limits.clone(),
        f.history_fails.clone(),
        f.history_gate.clone(),
    );
    let r = start(f, gw).await;
    hold(&gate);
    r.send(Command::OpenChannel("C1".into()));
    r.until(|v| v.history_pending).await;
    reconnect(&r).await;
    r.settle().await;
    assert_eq!(count(&calls, "history C1"), 2, "both on their way");
    let lost = slack_api::Error::Slack { code: "no".into() };
    fails.lock().unwrap().insert("C1".into(), lost);
    one(&gate);
    r.settle().await;
    let limited = slack_api::Error::RateLimited {
        retry_after: Duration::from_secs(30),
    };
    fails.lock().unwrap().insert("C1".into(), limited);
    *limits.lock().unwrap() = vec![Duration::from_secs(30)];
    one(&gate);
    tokio::time::sleep(Duration::from_secs(120)).await;
    assert_eq!(count(&calls, "history C1"), 3);
    // Another window's answer clears the error: C1 must not look on its way again.
    release(&gate);
    r.send(Command::Window(WindowCommand::Open("C2".into())));
    let v = r.until(|v| v.status == Status::Ready).await;
    assert!(!v.history_pending && !v.latest_known);
}
