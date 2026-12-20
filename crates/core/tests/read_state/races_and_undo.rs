use super::*;

#[tokio::test(start_paused = true)]
async fn refresh_during_sync_runs_again_with_refetch() {
    let r = start().await;
    r.open("C1").await;
    r.settle().await;
    let gate = Arc::new(Semaphore::new(0));
    *r.s.boot_gate.lock().unwrap() = Some(gate.clone());
    let boots = r.s.boots.load(Ordering::SeqCst);
    let fetched = r.s.histories.lock().unwrap().len();
    r.send(Command::Refresh);
    r.settle().await;
    // The first refresh waits in `user_boot`; a second one is asked for meanwhile.
    assert_eq!(r.s.boots.load(Ordering::SeqCst), boots + 1);
    r.send(Command::Refresh);
    r.settle().await;
    gate.add_permits(10);
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert_eq!(r.s.boots.load(Ordering::SeqCst), boots + 2);
    // Each run refetched the open conversation.
    let histories = r.s.histories.lock().unwrap()[fetched..].to_vec();
    assert_eq!(histories, ["C1", "C1"]);
}

#[tokio::test(start_paused = true)]
async fn back_does_not_push() {
    let r = start().await;
    r.open("C1").await;
    r.open("C2").await;
    r.open("C3").await;
    assert!(r.core.view().can_back);
    r.send(Command::Back);
    let v = r.until(|v| v.selected.as_deref() == Some("C2")).await;
    assert!(v.can_back && v.can_forward);
    r.send(Command::Back);
    let v = r.until(|v| v.selected.as_deref() == Some("C1")).await;
    assert!(!v.can_back && v.can_forward);
    r.send(Command::Forward);
    r.until(|v| v.selected.as_deref() == Some("C2")).await;
    r.send(Command::Forward);
    let v = r.until(|v| v.selected.as_deref() == Some("C3")).await;
    assert!(v.can_back && !v.can_forward);
}

#[tokio::test(start_paused = true)]
async fn mark_unread_during_in_flight_mark_all_stays_unread() {
    let r = start().await;
    // The mark all read's first mark waits 30 s for its retry.
    r.s.limit_once
        .lock()
        .unwrap()
        .insert("C1".into(), Duration::from_secs(30));
    r.send(Command::MarkAllRead);
    r.until(|v| unread_ids(v).is_empty()).await;
    r.settle().await;
    r.send(Command::MarkUnread {
        channel: "C1".into(),
        ts: T3.into(),
    });
    r.until(|v| row(v, "C1").unread).await;
    tokio::time::sleep(Duration::from_secs(40)).await;
    assert!(row(&r.core.view(), "C1").unread);
    let c1: Vec<String> = r
        .marks()
        .into_iter()
        .filter(|m| m.0 == "C1")
        .map(|m| m.1)
        .collect();
    // Slack's last word on C1 is the unread cursor.
    assert_eq!(c1.last(), Some(&ts_before(T3)), "{c1:?}");
    assert_eq!(landed(&r, "C1"), [ts_before(T3)]);
}

#[tokio::test(start_paused = true)]
async fn new_mark_all_cancels_rate_limited_undo_remark() {
    let r = start().await;
    r.send(Command::MarkAllRead);
    r.until(|v| unread_ids(v).is_empty()).await;
    // Every mark is sent and the drain is idle.
    tokio::time::sleep(Duration::from_secs(5)).await;
    // The undo's first mark back (C1) waits 30 s.
    r.s.limit_once
        .lock()
        .unwrap()
        .insert("C1".into(), Duration::from_secs(30));
    r.send(Command::UndoMarkAllRead);
    r.until(|v| unread_ids(v) == ["C1", "C2", "D1"]).await;
    r.settle().await;
    r.send(Command::MarkAllRead);
    r.until(|v| unread_ids(v).is_empty()).await;
    tokio::time::sleep(Duration::from_secs(40)).await;
    // Slack still holds T3, the new batch's cursor: the undo's retry of T1 is not sent.
    let tried = r
        .marks()
        .into_iter()
        .filter(|m| *m == ("C1".into(), T1.into()));
    assert_eq!(tried.count(), 1);
    let c1 = landed(&r, "C1");
    assert_eq!(c1.last().map(String::as_str), Some(T3), "{c1:?}");
    assert!(unread_ids(&r.core.view()).is_empty());
}

#[tokio::test(start_paused = true)]
async fn undo_after_mark_unread_keeps_unread_cursor() {
    let r = start().await;
    // C1's mark all read mark waits 30 s for its retry.
    r.s.limit_once
        .lock()
        .unwrap()
        .insert("C1".into(), Duration::from_secs(30));
    r.send(Command::MarkAllRead);
    r.until(|v| unread_ids(v).is_empty()).await;
    r.settle().await;
    r.send(Command::MarkUnread {
        channel: "C1".into(),
        ts: T2.into(),
    });
    r.until(|v| row(v, "C1").unread).await;
    r.settle().await;
    r.send(Command::UndoMarkAllRead);
    r.until(|v| unread_ids(v) == ["C1", "C2", "D1"]).await;
    tokio::time::sleep(Duration::from_secs(40)).await;
    assert!(row(&r.core.view(), "C1").unread);
    let c1 = landed(&r, "C1");
    // The user's mark unread came after the mark all read: Slack keeps it.
    assert_eq!(c1.last(), Some(&ts_before(T2)), "{c1:?}");
}

#[tokio::test(start_paused = true)]
async fn late_mark_all_echo_does_not_override_mark_unread() {
    let r = start().await;
    r.s.limit_once
        .lock()
        .unwrap()
        .insert("C1".into(), Duration::from_secs(30));
    r.send(Command::MarkAllRead);
    r.until(|v| unread_ids(v).is_empty()).await;
    r.settle().await;
    r.send(Command::MarkUnread {
        channel: "C1".into(),
        ts: T3.into(),
    });
    r.until(|v| row(v, "C1").unread).await;
    tokio::time::sleep(Duration::from_secs(40)).await;
    // The echoes of what was sent, in order: the mark all read's, then the unread one.
    echo(&r, "C1", T3, 0);
    echo(&r, "C1", &ts_before(T3), 1);
    r.settle().await;
    assert!(row(&r.core.view(), "C1").unread);
    assert_eq!(landed(&r, "C1").last(), Some(&ts_before(T3)));
}

#[tokio::test(start_paused = true)]
async fn rate_limited_unread_resend_does_not_undo_a_later_read() {
    let r = start().await;
    r.open("C1").await;
    r.send(Command::MarkRead {
        channel: "C1".into(),
    });
    r.until(|v| !row(v, "C1").unread).await;
    r.settle().await;
    // The mark unread waits 30 s for its retry.
    r.s.limit_once
        .lock()
        .unwrap()
        .insert("C1".into(), Duration::from_secs(30));
    r.send(Command::MarkUnread {
        channel: "C1".into(),
        ts: T3.into(),
    });
    r.until(|v| row(v, "C1").unread).await;
    r.settle().await;
    // Opened again and seen: read.
    r.open("C3").await;
    r.open("C1").await;
    r.send(Command::ViewedLatest {
        channel: "C1".into(),
    });
    r.until(|v| !row(v, "C1").unread).await;
    tokio::time::sleep(Duration::from_secs(40)).await;
    // The retry sent the read wish: the unread cursor never landed.
    assert_eq!(landed(&r, "C1"), [T3, T3]);
    assert!(!row(&r.core.view(), "C1").unread);
    // Slack's echo of the read keeps it read.
    echo(&r, "C1", T3, 0);
    r.settle().await;
    assert!(!row(&r.core.view(), "C1").unread);
}

#[tokio::test(start_paused = true)]
async fn second_undo_keeps_rate_limited_remark() {
    let r = start().await;
    r.send(Command::MarkAllRead);
    r.until(|v| unread_ids(v).is_empty()).await;
    // C1 is sent at once; C2 and D1 still wait.
    r.settle().await;
    r.s.limit_once
        .lock()
        .unwrap()
        .insert("C1".into(), Duration::from_secs(30));
    // Marks C1 back to T1: rate limited.
    r.send(Command::UndoMarkAllRead);
    r.until(|v| unread_ids(v) == ["C1", "C2", "D1"]).await;
    r.settle().await;
    // Queued behind the running drain's spacing, then undone before it is sent.
    r.send(Command::MarkAllRead);
    r.until(|v| unread_ids(v).is_empty()).await;
    r.settle().await;
    r.send(Command::UndoMarkAllRead);
    r.until(|v| unread_ids(v) == ["C1", "C2", "D1"]).await;
    tokio::time::sleep(Duration::from_secs(40)).await;
    assert!(row(&r.core.view(), "C1").unread);
    let c1 = landed(&r, "C1");
    assert_eq!(c1.last().map(String::as_str), Some(T1), "{c1:?}");
    assert_eq!(landed(&r, "D1").last().map(String::as_str), Some(T2));
}
