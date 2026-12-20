use super::*;

#[tokio::test(start_paused = true)]
async fn read_after_other_device_unread_is_sent() {
    let r = start().await;
    r.open("C1").await;
    r.send(Command::MarkRead {
        channel: "C1".into(),
    });
    r.until(|v| !row(v, "C1").unread).await;
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert_eq!(landed(&r, "C1"), [T3]);
    // Another device marks it unread.
    echo(&r, "C1", &ts_before(T3), 1);
    r.until(|v| row(v, "C1").unread).await;
    read_c1_again(&r).await;
    assert_eq!(landed(&r, "C1"), [T3, T3]);
}

#[tokio::test(start_paused = true)]
async fn read_after_reconnect_unread_is_sent() {
    let r = start().await;
    r.open("C1").await;
    r.send(Command::MarkRead {
        channel: "C1".into(),
    });
    r.until(|v| !row(v, "C1").unread).await;
    r.settle().await;
    // Offline meanwhile another device marked it unread: the reconnect's counts say T1.
    r.gw.send(GatewayEvent::Connected).unwrap();
    r.until(|v| row(v, "C1").unread).await;
    r.settle().await;
    read_c1_again(&r).await;
    assert_eq!(landed(&r, "C1"), [T3, T3]);
}

#[tokio::test(start_paused = true)]
async fn other_device_read_at_earlier_sent_ts_applies() {
    let r = start().await;
    r.open("C1").await;
    r.send(Command::MarkRead {
        channel: "C1".into(),
    });
    r.until(|v| !row(v, "C1").unread).await;
    r.settle().await;
    // Our own echo of T3.
    echo(&r, "C1", T3, 0);
    r.settle().await;
    // Another device marks it unread, then read at T3 again.
    echo(&r, "C1", &ts_before(T3), 1);
    r.until(|v| row(v, "C1").unread).await;
    echo(&r, "C1", T3, 0);
    r.until(|v| !row(v, "C1").unread).await;
    tokio::time::sleep(Duration::from_secs(5)).await;
    assert_eq!(landed(&r, "C1"), [T3]);
}

#[tokio::test(start_paused = true)]
async fn counts_and_full_sync_during_pending_send_are_never_sent_back() {
    let r = start().await;
    r.open("C1").await;
    r.send(Command::MarkRead {
        channel: "C1".into(),
    });
    r.until(|v| !row(v, "C1").unread).await;
    tokio::time::sleep(Duration::from_secs(2)).await;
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
    // A reconnect's counts and a full sync both say T1 meanwhile.
    r.gw.send(GatewayEvent::Connected).unwrap();
    r.settle().await;
    r.send(Command::Refresh);
    tokio::time::sleep(Duration::from_secs(40)).await;
    let wish = ts_before(T3);
    assert_eq!(landed(&r, "C1"), [T3.to_string(), wish.clone()]);
    assert!(!r.marks().contains(&("C1".into(), T1.into())));
    assert!(row(&r.core.view(), "C1").unread);
    assert_eq!(divider(&r.core.view()).as_deref(), Some(T3));
    // Settled: the next counts show as they are, and are not sent.
    let sent = r.marks().len();
    r.gw.send(GatewayEvent::Connected).unwrap();
    tokio::time::sleep(Duration::from_secs(5)).await;
    assert_eq!(r.marks().len(), sent);
}

#[tokio::test(start_paused = true)]
async fn failed_send_keeps_newer_wish() {
    let r = start().await;
    let gate = Arc::new(Semaphore::new(0));
    *r.s.mark_gate.lock().unwrap() = Some(gate.clone());
    r.s.fail_once.lock().unwrap().insert("C1".into());
    r.send(Command::MarkAllRead);
    r.until(|v| unread_ids(v).is_empty()).await;
    r.settle().await;
    // C1's T3 is in flight; the user marks C1 unread meanwhile; then T3 fails.
    r.send(Command::MarkUnread {
        channel: "C1".into(),
        ts: T3.into(),
    });
    r.until(|v| row(v, "C1").unread).await;
    gate.add_permits(100);
    tokio::time::sleep(Duration::from_secs(10)).await;
    assert_eq!(landed(&r, "C1"), [ts_before(T3)]);
    assert!(row(&r.core.view(), "C1").unread);
}

#[tokio::test(start_paused = true)]
async fn single_read_is_not_queued_behind_mark_all() {
    let r = start_with(80).await;
    r.send(Command::MarkAllRead);
    r.until(|v| unread_ids(v).is_empty()).await;
    r.settle().await;
    let t4 = "1700000400.000000";
    r.gw.send(GatewayEvent::Event(Event::Message {
        channel: "C3".into(),
        message: msg(t4, "U1"),
    }))
    .unwrap();
    r.until(|v| unread_ids(v) == ["C3"]).await;
    r.send(Command::MarkRead {
        channel: "C3".into(),
    });
    r.until(|v| unread_ids(v).is_empty()).await;
    tokio::time::sleep(Duration::from_millis(1500)).await;
    assert_eq!(landed(&r, "C3"), [t4]);
    // The batch is far from done.
    assert!(r.marks().len() < 10, "{}", r.marks().len());
}

#[tokio::test(start_paused = true)]
async fn queued_mark_all_does_not_move_back_past_other_device_read() {
    let r = start_with(80).await;
    r.send(Command::MarkAllRead);
    r.until(|v| unread_ids(v).is_empty()).await;
    r.settle().await;
    // C40 waits in the batch; a newer message comes and another device reads it.
    let t4 = "1700000400.000000";
    r.gw.send(GatewayEvent::Event(Event::Message {
        channel: "C40".into(),
        message: msg(t4, "U1"),
    }))
    .unwrap();
    r.settle().await;
    // The echo raises the wish past the press-time cursor (T3): without it, T3 goes out.
    echo(&r, "C40", t4, 0);
    r.settle().await;
    assert!(!row(&r.core.view(), "C40").unread);
    tokio::time::sleep(Duration::from_secs(150)).await;
    let c40: Vec<String> = r
        .marks()
        .into_iter()
        .filter(|m| m.0 == "C40")
        .map(|m| m.1)
        .collect();
    assert_eq!(c40, [t4]);
    assert_eq!(landed(&r, "C83"), [T3]);
}

#[tokio::test(start_paused = true)]
async fn rate_limited_changed_wish_waits() {
    let r = start().await;
    let gate = Arc::new(Semaphore::new(0));
    *r.s.mark_gate.lock().unwrap() = Some(gate.clone());
    r.s.limit_once
        .lock()
        .unwrap()
        .insert("C1".into(), Duration::from_secs(30));
    r.send(Command::MarkAllRead);
    r.until(|v| unread_ids(v).is_empty()).await;
    r.settle().await;
    // Another device reads C1 further while the first mark is in the call, then Slack limits it.
    let t4 = "1700000400.000000";
    echo(&r, "C1", t4, 0);
    r.settle().await;
    gate.add_permits(100);
    tokio::time::sleep(Duration::from_secs(60)).await;
    let marks = r.s.marks.lock().unwrap().clone();
    let c1: Vec<Instant> = marks.iter().filter(|m| m.0 == "C1").map(|m| m.2).collect();
    assert_eq!(c1.len(), 2, "{marks:?}");
    assert!(c1[1] - c1[0] >= Duration::from_secs(30));
}

#[tokio::test(start_paused = true)]
async fn message_after_mark_all_stays_unread() {
    let r = start_with(80).await;
    r.send(Command::MarkAllRead);
    r.until(|v| unread_ids(v).is_empty()).await;
    r.settle().await;
    // C40 waits in the batch; a mention comes after the press.
    let t4 = "1700000400.000000";
    r.gw.send(GatewayEvent::Event(Event::Message {
        channel: "C40".into(),
        message: mention(t4),
    }))
    .unwrap();
    let v = r.until(|v| row(v, "C40").unread).await;
    assert_eq!(row(&v, "C40").mentions, 1);
    tokio::time::sleep(Duration::from_secs(150)).await;
    // Slack ends at the press-time cursor: the mention stays unread.
    assert_eq!(sent(&r, "C40"), [T3]);
    assert_eq!(landed(&r, "C40"), [T3]);
    echo(&r, "C40", T3, 1);
    r.settle().await;
    let v = r.core.view();
    assert!(row(&v, "C40").unread);
    assert_eq!(row(&v, "C40").mentions, 1);
}

#[tokio::test(start_paused = true)]
async fn busy_channel_does_not_block_drain() {
    let r = start().await;
    let gate = Arc::new(Semaphore::new(0));
    *r.s.mark_gate.lock().unwrap() = Some(gate.clone());
    r.send(Command::MarkAllRead);
    r.until(|v| unread_ids(v).is_empty()).await;
    r.settle().await;
    // C1's mark is in flight; messages keep coming in C1 during each call.
    for i in 0..5 {
        r.gw.send(GatewayEvent::Event(Event::Message {
            channel: "C1".into(),
            message: msg(&format!("17000004{i:02}.000000"), "U1"),
        }))
        .unwrap();
        r.settle().await;
        gate.add_permits(1);
        r.settle().await;
    }
    gate.add_permits(100);
    tokio::time::sleep(Duration::from_secs(10)).await;
    assert_eq!(sent(&r, "C1"), [T3]);
    assert_eq!(landed(&r, "C2"), [T3]);
    assert_eq!(landed(&r, "D1"), [T3]);
}

#[tokio::test(start_paused = true)]
async fn undo_restores_channel_already_marked() {
    let r = start().await;
    r.send(Command::MarkAllRead);
    r.until(|v| unread_ids(v).is_empty()).await;
    r.settle().await;
    // A message comes in D1 before its turn (2.4 s); then it is sent and Slack echoes it.
    let t4 = "1700000400.000000";
    r.gw.send(GatewayEvent::Event(Event::Message {
        channel: "D1".into(),
        message: msg(t4, "U1"),
    }))
    .unwrap();
    tokio::time::sleep(Duration::from_millis(2600)).await;
    let took = landed(&r, "D1");
    assert_eq!(took.len(), 1);
    echo(&r, "D1", &took[0], u32::from(took[0] != t4));
    r.settle().await;
    r.send(Command::UndoMarkAllRead);
    r.until(|v| unread_ids(v) == ["C1", "C2", "D1"]).await;
    tokio::time::sleep(Duration::from_secs(10)).await;
    assert_eq!(landed(&r, "D1").last().map(String::as_str), Some(T2));
}

#[tokio::test(start_paused = true)]
async fn stale_sync_does_not_cancel_mark_all() {
    let r = start_with(80).await;
    r.open("C40").await;
    r.send(Command::MarkRead {
        channel: "C40".into(),
    });
    r.until(|v| !row(v, "C40").unread).await;
    r.settle().await;
    r.send(Command::MarkUnread {
        channel: "C40".into(),
        ts: T3.into(),
    });
    r.until(|v| row(v, "C40").unread).await;
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert_eq!(landed(&r, "C40"), [T3.to_string(), ts_before(T3)]);
    r.open("C1").await;
    // Counts fetched before the mark unread landed still say read at T3.
    r.s.counts_read
        .lock()
        .unwrap()
        .insert("C40".into(), T3.into());
    r.send(Command::MarkAllRead);
    r.until(|v| unread_ids(v).is_empty()).await;
    r.settle().await;
    // C40 still waits in the batch when the stale counts apply.
    r.gw.send(GatewayEvent::Connected).unwrap();
    r.settle().await;
    r.send(Command::Refresh);
    tokio::time::sleep(Duration::from_secs(150)).await;
    assert_eq!(landed(&r, "C40").last().map(String::as_str), Some(T3));
    assert!(!row(&r.core.view(), "C40").unread);
}

#[tokio::test(start_paused = true)]
async fn rate_limited_mark_waits_full_retry_after() {
    let r = start().await;
    r.open("C1").await;
    r.s.limit_once
        .lock()
        .unwrap()
        .insert("C1".into(), Duration::from_secs(300));
    r.send(Command::MarkRead {
        channel: "C1".into(),
    });
    r.until(|v| !row(v, "C1").unread).await;
    r.settle().await;
    let first = r.s.marks.lock().unwrap()[0].2;
    // A newer wish during the wait replaces the stale one, but waits too.
    tokio::time::sleep(Duration::from_secs(100)).await;
    r.send(Command::MarkUnread {
        channel: "C1".into(),
        ts: T2.into(),
    });
    r.until(|v| row(v, "C1").unread).await;
    tokio::time::sleep(Duration::from_secs(195)).await;
    assert_eq!(r.marks(), [("C1".into(), T3.into())]);
    tokio::time::sleep(Duration::from_secs(10)).await;
    let marks = r.s.marks.lock().unwrap().clone();
    assert_eq!(marks.len(), 2, "{marks:?}");
    assert!(marks[1].2 - first >= Duration::from_secs(300));
    assert_eq!(marks[1].1, "1700000199.999999");
    assert_eq!(landed(&r, "C1"), ["1700000199.999999"]);
}
