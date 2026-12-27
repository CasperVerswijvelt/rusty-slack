use super::*;

#[tokio::test(start_paused = true)]
async fn mark_all_read_is_optimistic_and_spaces_calls() {
    let r = start().await;
    assert_eq!(unread_ids(&r.core.view()), ["C1", "C2", "D1"]);
    let t0 = Instant::now();
    r.send(Command::MarkAllRead);
    let v = r.until(|v| unread_ids(v).is_empty()).await;
    let toast = v.toast.clone().unwrap();
    assert_eq!(toast.text, "Marked all as read");
    assert_eq!(toast.undo, Some(Command::UndoMarkAllRead));
    // Optimistic: shown read before Slack heard of more than one.
    assert!(r.marks().len() <= 1);
    tokio::time::sleep(Duration::from_secs(5)).await;
    let marks = r.s.marks.lock().unwrap().clone();
    let ids: Vec<&str> = marks.iter().map(|m| m.0.as_str()).collect();
    assert_eq!(ids, ["C1", "C2", "D1"]);
    assert!(marks.iter().all(|m| m.1 == T3));
    assert!(marks[0].2 - t0 < Duration::from_millis(100));
    assert_eq!(marks[1].2 - marks[0].2, Duration::from_millis(1200));
    assert_eq!(marks[2].2 - marks[1].2, Duration::from_millis(1200));
    for id in ["C1", "C2", "D1"] {
        assert_eq!(landed(&r, id), [T3], "{id}");
    }
    assert!(unread_ids(&r.core.view()).is_empty());
}

#[tokio::test(start_paused = true)]
async fn mark_all_read_failure_toasts_and_retries_rate_limit() {
    let r = start().await;
    r.s.fail.lock().unwrap().insert("C2".into());
    r.s.limit_once
        .lock()
        .unwrap()
        .insert("D1".into(), Duration::from_secs(3));
    r.send(Command::MarkAllRead);
    r.until(|v| unread_ids(v).is_empty()).await;
    let v = r
        .until(|v| v.toast.as_ref().is_some_and(|t| t.undo.is_none()))
        .await;
    assert_eq!(
        v.toast.as_ref().unwrap().text,
        "Couldn't mark as read. Slack had a problem. Please try again."
    );
    tokio::time::sleep(Duration::from_secs(10)).await;
    // D1 was rate limited once: tried again after its Retry-After, then read.
    let marks = r.s.marks.lock().unwrap().clone();
    let d1: Vec<Instant> = marks.iter().filter(|m| m.0 == "D1").map(|m| m.2).collect();
    assert_eq!(d1.len(), 2);
    assert_eq!(d1[1] - d1[0], Duration::from_secs(3));
    assert_eq!(landed(&r, "C1"), [T3]);
    assert!(landed(&r, "C2").is_empty());
    assert_eq!(landed(&r, "D1"), [T3]);
}

#[tokio::test(start_paused = true)]
async fn undo_mark_all_read_restores_cursors() {
    let r = start().await;
    r.send(Command::MarkAllRead);
    r.until(|v| unread_ids(v).is_empty()).await;
    // C1 and C2 are sent (0 s, 1.2 s); D1 still waits (2.4 s).
    tokio::time::sleep(Duration::from_millis(1500)).await;
    r.send(Command::UndoMarkAllRead);
    let v = r.until(|v| unread_ids(v) == ["C1", "C2", "D1"]).await;
    assert_eq!(row(&v, "C2").mentions, 2);
    assert_eq!(row(&v, "D1").mentions, 1);
    assert_eq!(v.toast, None);
    tokio::time::sleep(Duration::from_secs(10)).await;
    // C1 and D1 go back to their old cursors; C2 had none (local only).
    assert_eq!(landed(&r, "C1"), [T3, T1]);
    assert_eq!(landed(&r, "C2"), [T3]);
    assert_eq!(landed(&r, "D1").last().map(String::as_str), Some(T2));
    assert_eq!(unread_ids(&r.core.view()), ["C1", "C2", "D1"]);
}

#[tokio::test(start_paused = true)]
async fn second_mark_all_after_window_undo_restores_only_new_batch() {
    let r = start().await;
    r.send(Command::MarkAllRead);
    r.until(|v| unread_ids(v).is_empty()).await;
    // Every mark is sent and the toast with its undo is gone.
    tokio::time::sleep(Duration::from_secs(25)).await;
    let t4 = "1700000400.000000";
    r.gw.send(GatewayEvent::Event(Event::Message {
        channel: "C3".into(),
        message: msg(t4, "U1"),
    }))
    .unwrap();
    r.until(|v| unread_ids(v) == ["C3"]).await;
    let sent = r.marks().len();
    r.send(Command::MarkAllRead);
    r.until(|v| unread_ids(v).is_empty()).await;
    r.settle().await;
    r.send(Command::UndoMarkAllRead);
    let v = r.until(|v| unread_ids(v) == ["C3"]).await;
    tokio::time::sleep(Duration::from_secs(5)).await;
    assert_eq!(unread_ids(&r.core.view()), ["C3"]);
    assert_eq!(unread_ids(&v), ["C3"]);
    // Only C3 is marked, then marked back; the first batch stays read on Slack.
    assert_eq!(
        r.marks()[sent..],
        [("C3".into(), t4.into()), ("C3".into(), T3.into())]
    );
}

#[tokio::test(start_paused = true)]
async fn mark_unread_during_mark_all_drain_stays_unread() {
    let r = start().await;
    r.send(Command::MarkAllRead);
    r.until(|v| unread_ids(v).is_empty()).await;
    // C1 is sent at once; D1 waits its turn (2.4 s).
    r.send(Command::MarkUnread {
        channel: "D1".into(),
        ts: T3.into(),
    });
    r.until(|v| row(v, "D1").unread).await;
    tokio::time::sleep(Duration::from_secs(5)).await;
    assert!(row(&r.core.view(), "D1").unread);
    assert_eq!(landed(&r, "D1"), [ts_before(T3)]);
    let d1: Vec<String> = r
        .marks()
        .into_iter()
        .filter(|m| m.0 == "D1")
        .map(|m| m.1)
        .collect();
    assert_eq!(d1, [ts_before(T3)]);
}

#[tokio::test(start_paused = true)]
async fn new_mark_all_cancels_undo_remarks() {
    let r = start().await;
    r.send(Command::MarkAllRead);
    r.until(|v| unread_ids(v).is_empty()).await;
    tokio::time::sleep(Duration::from_secs(3)).await;
    let sent = r.marks().len();
    // Marks C1 back to T1 now, D1 back to T2 1.2 s later.
    r.send(Command::UndoMarkAllRead);
    r.until(|v| unread_ids(v) == ["C1", "C2", "D1"]).await;
    r.settle().await;
    r.send(Command::MarkAllRead);
    r.until(|v| unread_ids(v).is_empty()).await;
    tokio::time::sleep(Duration::from_secs(5)).await;
    let after = r.marks()[sent..].to_vec();
    assert!(
        !after.contains(&("D1".into(), T2.into())),
        "the undo's marks back stop: {after:?}"
    );
    // The new batch's cursors are the last word on Slack.
    for id in ["C1", "C2", "D1"] {
        assert_eq!(landed(&r, id).last().map(String::as_str), Some(T3), "{id}");
    }
    assert!(unread_ids(&r.core.view()).is_empty());
}

/// Sleeps `secs` of the paused clock and says whether a toast still shows.
async fn toast_after(r: &Run, secs: u64) -> bool {
    tokio::time::sleep(Duration::from_secs(secs)).await;
    r.core.view().toast.is_some()
}

async fn marked_all() -> (Run, u64) {
    let r = start().await;
    r.send(Command::MarkAllRead);
    let v = r.until(|v| v.toast.is_some()).await;
    let seq = v.toast.as_ref().unwrap().seq;
    (r, seq)
}

#[tokio::test(start_paused = true)]
async fn an_undo_toast_stays_20_s_and_its_undo_goes_with_it() {
    let (r, _) = marked_all().await;
    assert!(toast_after(&r, 19).await);
    assert!(!toast_after(&r, 2).await);
    r.send(Command::UndoMarkAllRead);
    r.settle().await;
    assert!(unread_ids(&r.core.view()).is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_toast_under_the_pointer_or_focus_waits_and_keeps_its_undo() {
    let (r, seq) = marked_all().await;
    assert!(toast_after(&r, 15).await);
    r.send(Command::ToastOver { seq, over: true });
    assert!(toast_after(&r, 60).await);
    // Still undoable long after the clock's 20 s.
    r.send(Command::UndoMarkAllRead);
    r.until(|v| unread_ids(v) == ["C1", "C2", "D1"]).await;
}

#[tokio::test(start_paused = true)]
async fn a_held_toast_goes_on_with_the_time_left_at_least_3_s() {
    let (r, seq) = marked_all().await;
    assert!(toast_after(&r, 5).await);
    r.send(Command::ToastOver { seq, over: true });
    assert!(toast_after(&r, 30).await);
    r.send(Command::ToastOver { seq, over: false });
    assert!(toast_after(&r, 14).await);
    assert!(!toast_after(&r, 2).await);

    r.send(Command::MarkUnread {
        channel: "C1".into(),
        ts: T3.into(),
    });
    r.send(Command::MarkAllRead);
    let seq = r
        .until(|v| v.toast.is_some())
        .await
        .toast
        .as_ref()
        .unwrap()
        .seq;
    assert!(toast_after(&r, 19).await);
    r.send(Command::ToastOver { seq, over: true });
    assert!(toast_after(&r, 30).await);
    r.send(Command::ToastOver { seq, over: false });
    assert!(toast_after(&r, 2).await);
    assert!(!toast_after(&r, 2).await);
}

#[tokio::test(start_paused = true)]
async fn with_a_reader_an_action_toast_stays_60_s_longer_only_under_pointer_or_focus() {
    let (r, _) = marked_all().await;
    r.send(Command::ReaderActive(true));
    assert!(toast_after(&r, 59).await);
    assert!(!toast_after(&r, 2).await);

    r.send(Command::MarkUnread {
        channel: "C1".into(),
        ts: T3.into(),
    });
    r.send(Command::MarkAllRead);
    let seq = r
        .until(|v| v.toast.is_some())
        .await
        .toast
        .as_ref()
        .unwrap()
        .seq;
    assert!(toast_after(&r, 30).await);
    r.send(Command::ToastOver { seq, over: true });
    assert!(toast_after(&r, 90).await);
    r.send(Command::ToastOver { seq, over: false });
    assert!(toast_after(&r, 29).await);
    assert!(!toast_after(&r, 2).await);

    // A newer toast replaces it, and without an action it goes as ever.
    r.send(Command::ShowToast {
        text: "Link copied".into(),
    });
    r.until(|v| v.toast.as_ref().is_some_and(|t| t.text == "Link copied"))
        .await;
    assert!(toast_after(&r, 4).await);
    assert!(!toast_after(&r, 2).await);
    // A hold on a toast that is gone holds nothing.
    r.send(Command::ToastOver { seq: 1, over: true });
    r.send(Command::ShowToast {
        text: "Again".into(),
    });
    r.until(|v| v.toast.is_some()).await;
    assert!(!toast_after(&r, 6).await);
}

#[tokio::test(start_paused = true)]
async fn a_toast_whose_button_was_pressed_goes_at_once() {
    let (r, seq) = marked_all().await;
    r.send(Command::ReaderActive(true));
    // Another toast's button leaves this one.
    r.send(Command::ToastUsed { seq: seq + 1 });
    assert!(toast_after(&r, 1).await);
    r.send(Command::ToastUsed { seq });
    r.until(|v| v.toast.is_none()).await;
}
