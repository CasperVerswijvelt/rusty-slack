use super::*;

#[test]
fn ts_before_handles_carry() {
    assert_eq!(ts_before("1700000000.000100"), "1700000000.000099");
    assert_eq!(ts_before("1700000000.000000"), "1699999999.999999");
    assert_eq!(ts_before("1700000000.5"), "1700000000.499999");
    assert_eq!(ts_before("1700000000"), "1699999999.999999");
}

#[tokio::test(start_paused = true)]
async fn mark_unread_sets_cursor_before_message() {
    let r = start().await;
    r.open("C1").await;
    r.send(Command::MarkRead {
        channel: "C1".into(),
    });
    r.until(|v| !row(v, "C1").unread).await;
    r.send(Command::MarkUnread {
        channel: "C1".into(),
        ts: T2.into(),
    });
    r.until(|v| row(v, "C1").unread).await;
    // The second mark waits out the spacing after the first.
    tokio::time::sleep(Duration::from_secs(2)).await;
    let before = "1700000199.999999";
    assert_eq!(
        r.marks(),
        [("C1".into(), T3.into()), ("C1".into(), before.into())]
    );
    assert_eq!(landed(&r, "C1").last().map(String::as_str), Some(before));
    // Our own echo of the backwards mark: shown as it is, unread.
    echo(&r, "C1", before, 2);
    r.settle().await;
    assert!(row(&r.core.view(), "C1").unread);
}

#[tokio::test(start_paused = true)]
async fn first_unread_is_divider_ts() {
    let r = start().await;
    // C1's cursor is at T1: the divider sits on T2.
    let v = r.open("C1").await;
    assert_eq!(first_unread_ts(&v).as_deref(), Some(T2));
    // C3 is read: no divider.
    let v = r.open("C3").await;
    assert_eq!(first_unread_ts(&v), None);
}

#[tokio::test(start_paused = true)]
async fn mark_unread_moves_divider() {
    let r = start().await;
    let v = r.open("C1").await;
    assert_eq!(divider(&v).as_deref(), Some(T2));
    r.send(Command::MarkUnread {
        channel: "C1".into(),
        ts: T3.into(),
    });
    let v = r.until(|v| divider(v).as_deref() == Some(T3)).await;
    assert!(row(&v, "C1").unread);
    r.send(Command::MarkUnread {
        channel: "C1".into(),
        ts: T1.into(),
    });
    r.until(|v| divider(v).as_deref() == Some(T1)).await;
}

#[tokio::test(start_paused = true)]
async fn mark_unread_survives_viewed_latest_until_reopen() {
    let r = start().await;
    r.open("C1").await;
    r.send(Command::MarkUnread {
        channel: "C1".into(),
        ts: T3.into(),
    });
    r.until(|v| row(v, "C1").unread).await;
    r.settle().await;
    let sent = r.marks().len();
    // Seeing the newest message does not mark it read again.
    r.send(Command::ViewedLatest {
        channel: "C1".into(),
    });
    tokio::time::sleep(Duration::from_secs(3)).await;
    assert!(row(&r.core.view(), "C1").unread);
    assert_eq!(r.marks().len(), sent);
    // Esc still marks it read.
    r.send(Command::MarkRead {
        channel: "C1".into(),
    });
    r.until(|v| !row(v, "C1").unread).await;
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert_eq!(landed(&r, "C1").last().map(String::as_str), Some(T3));
    // Unread again, then opened again: seeing the newest message marks it.
    r.send(Command::MarkUnread {
        channel: "C1".into(),
        ts: T3.into(),
    });
    r.until(|v| row(v, "C1").unread).await;
    r.open("C3").await;
    r.open("C1").await;
    r.send(Command::ViewedLatest {
        channel: "C1".into(),
    });
    r.until(|v| !row(v, "C1").unread).await;
}

#[tokio::test(start_paused = true)]
async fn mark_failure_toasts_drops_wish_and_shows_next_server_value() {
    let r = start().await;
    r.open("C1").await;
    r.send(Command::MarkRead {
        channel: "C1".into(),
    });
    r.until(|v| !row(v, "C1").unread).await;
    tokio::time::sleep(Duration::from_secs(2)).await;
    r.s.fail.lock().unwrap().insert("C1".into());
    r.send(Command::MarkUnread {
        channel: "C1".into(),
        ts: T3.into(),
    });
    let v = r.until(|v| v.toast.is_some()).await;
    assert_eq!(
        v.toast.as_ref().unwrap().text,
        "Couldn't mark as unread. Slack had a problem. Please try again."
    );
    assert_eq!(v.status, Status::Ready);
    assert_eq!(landed(&r, "C1"), [T3]);
    // No wish is left: the next server value shows.
    echo(&r, "C1", T3, 0);
    r.until(|v| !row(v, "C1").unread).await;
    tokio::time::sleep(Duration::from_secs(5)).await;
    assert_eq!(landed(&r, "C1"), [T3]);
}

#[tokio::test(start_paused = true)]
async fn invalid_auth_on_mark_signs_out() {
    let r = start().await;
    r.open("C1").await;
    r.s.dead.store(true, Ordering::SeqCst);
    r.send(Command::MarkRead {
        channel: "C1".into(),
    });
    r.until(|v| v.status == Status::SignedOut { by_user: false })
        .await;
    assert!(landed(&r, "C1").is_empty());
}
