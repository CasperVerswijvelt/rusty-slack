//! A channel left while a sync is on its way.

use crate::realtime_support::*;

/// `boot` is read before the leave and answers after it.
#[tokio::test(start_paused = true)]
async fn a_sync_from_before_a_leave_does_not_bring_the_channel_back() {
    let path = std::env::temp_dir().join(format!("slack-core-left-{}.sqlite", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let store = || Store::open(&path).unwrap();
    let (f, gw) = fake();
    let boot_gate = f.boot_gate.clone();
    let r = start_on(store(), f, gw).await;
    hold(&boot_gate);
    r.send(Command::Refresh);
    r.settle().await;
    r.event(Event::Left {
        channel: "C2".into(),
    });
    r.until(|v| !has_row(v, "C2")).await;
    release(&boot_gate);
    r.settle().await;
    assert!(!has_row(&r.core.view(), "C2"));
    let cached = store().conversations().unwrap();
    assert!(!cached.iter().any(|c| c.id == "C2"), "nor in the cache");
    // Slack lists it in a later one: joined again elsewhere.
    r.send(Command::Refresh);
    r.until(|v| has_row(v, "C2")).await;
    drop(r);
    let _ = std::fs::remove_file(&path);
}

/// `boot` read while our own leave is unanswered, or before its answer.
#[tokio::test(start_paused = true)]
async fn a_sync_during_our_leave_does_not_bring_the_channel_back() {
    let (f, gw) = fake();
    let (leave_gate, boot_gate) = (f.leave_gate.clone(), f.boot_gate.clone());
    let r = start(f, gw).await;
    hold(&leave_gate);
    r.send(Command::Leave {
        channel: "C2".into(),
    });
    r.until(|v| !has_row(v, "C2")).await;
    r.send(Command::Refresh);
    r.settle().await;
    assert!(!has_row(&r.core.view(), "C2"), "the leave is on its way");
    hold(&boot_gate);
    r.send(Command::Refresh);
    r.settle().await;
    release(&leave_gate);
    r.settle().await;
    release(&boot_gate);
    r.settle().await;
    assert!(
        !has_row(&r.core.view(), "C2"),
        "boot from before the answer"
    );
    r.send(Command::Refresh);
    r.until(|v| has_row(v, "C2")).await;
}
