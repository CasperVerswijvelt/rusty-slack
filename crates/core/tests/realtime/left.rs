//! A channel left or joined while a sync is on its way.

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

/// A refused leave brings the row back as the sync meanwhile read it, not as it was.
#[tokio::test(start_paused = true)]
async fn a_refused_leave_brings_back_what_a_sync_read_meanwhile() {
    let (f, gw) = fake();
    let (gate, counted, fails) = (
        f.leave_gate.clone(),
        f.counts.clone(),
        f.leave_fails.clone(),
    );
    let r = start(f, gw).await;
    fails.store(true, Ordering::SeqCst);
    hold(&gate);
    r.send(Command::Leave {
        channel: "C2".into(),
    });
    r.until(|v| !has_row(v, "C2")).await;
    *counted.lock().unwrap() = counts(&[
        ("C1", false, 0, B, B),
        ("C2", true, 3, C, B),
        ("D1", false, 0, B, B),
        ("G1", false, 0, B, B),
    ]);
    r.send(Command::Refresh);
    r.settle().await;
    release(&gate);
    r.until(|v| has_row(v, "C2") && row(v, "C2").mentions == 3)
        .await;
}

/// The list was read before the join: a first one, and one after a leave.
#[tokio::test(start_paused = true)]
async fn a_sync_from_before_a_join_keeps_the_channel() {
    for (id, leave_first) in [("C9", false), ("C2", true)] {
        let path = std::env::temp_dir().join(format!(
            "slack-core-joined-{id}-{}.sqlite",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&path);
        let store = || Store::open(&path).unwrap();
        let (f, gw) = fake();
        let boot_gate = f.boot_gate.clone();
        let r = start_on(store(), f, gw).await;
        hold(&boot_gate);
        r.send(Command::Refresh);
        r.settle().await;
        if leave_first {
            r.event(Event::Left { channel: id.into() });
            r.until(|v| !has_row(v, id)).await;
        }
        r.event(Event::Joined {
            conversation: api_conv(id, "joined", ApiKind::Channel, None),
        });
        r.until(|v| has_row(v, id)).await;
        release(&boot_gate);
        r.settle().await;
        assert!(has_row(&r.core.view(), id), "{id}");
        let cached = store().conversations().unwrap();
        assert!(cached.iter().any(|c| c.id == id), "{id} in the cache");
        drop(r);
        let _ = std::fs::remove_file(&path);
    }
}
