use super::*;

#[tokio::test(start_paused = true)]
async fn unreads_groups_mentions_first() {
    let r = start().await;
    r.show(ViewKind::Unreads).await;
    let v = r.until(loaded).await;
    let ids: Vec<&str> = groups(&v).iter().map(|g| g.channel.as_str()).collect();
    // Mentions first (#random, then the DM), then the rest in sidebar order.
    assert_eq!(ids, ["C2", "D1", "C1"]);
    let g = &groups(&v)[0];
    assert_eq!(g.title, "#random");
    assert_eq!(g.mentions, 2);
    // Messages after the read cursor; their unknown author is fetched.
    assert_eq!(g.rows.len(), 2);
    assert!(!g.more);
    assert_eq!(g.rows[0].author, "u9");
    let ranges = r.s.ranges.lock().unwrap().clone();
    assert!(ranges.contains(&("C2".into(), Some(T1.into()), 20)));
}

#[tokio::test(start_paused = true)]
async fn unreads_caps_groups_and_messages() {
    let s = Shared {
        extra: 30,
        range_count: 30,
        ..Shared::default()
    };
    let r = start_with(s, store_at(None)).await;
    r.show(ViewKind::Unreads).await;
    let v = r.until(loaded).await;
    assert_eq!(groups(&v).len(), 25);
    assert!(groups(&v).iter().all(|g| g.rows.len() == 20));
    // More than 20 unread: the view says so (#71).
    assert!(groups(&v).iter().all(|g| g.more));
    assert_eq!(r.s.ranges.lock().unwrap().len(), 25);
    let max = r.s.max_in_flight.load(Ordering::SeqCst);
    assert!(max > 1 && max <= 4, "{max} fetches at once");
}

#[tokio::test(start_paused = true)]
async fn unreads_group_mark_read_removes_group() {
    let r = start().await;
    r.show(ViewKind::Unreads).await;
    r.until(loaded).await;
    r.send(Command::MarkGroupRead {
        channel: "C1".into(),
    });
    let v = r.until(|v| groups(v).len() == 2).await;
    assert!(!row(&v, "C1").unread);
    assert!(groups(&v).iter().all(|g| g.channel != "C1"));
    r.settle().await;
    // Up to the newest of Slack's latest and the group's messages.
    assert_eq!(*r.s.marks.lock().unwrap(), [("C1".into(), T3.into())]);
}

#[tokio::test(start_paused = true)]
async fn unreads_drops_group_on_remote_mark() {
    let r = start().await;
    r.show(ViewKind::Unreads).await;
    r.until(loaded).await;
    r.gw.send(GatewayEvent::Event(Event::Marked {
        channel: "C1".into(),
        ts: T3.into(),
        unread_count: Some(0),
        mention_count: Some(0),
    }))
    .unwrap();
    r.until(|v| group_ids(v) == ["C2", "D1"]).await;
}

#[tokio::test(start_paused = true)]
async fn unreads_drops_group_on_row_menu_mark_read() {
    let r = start().await;
    r.show(ViewKind::Unreads).await;
    r.until(loaded).await;
    r.send(Command::MarkRead {
        channel: "C1".into(),
    });
    r.until(|v| group_ids(v) == ["C2", "D1"]).await;
}

#[tokio::test(start_paused = true)]
async fn unreads_drops_group_on_leave() {
    let r = start().await;
    r.show(ViewKind::Unreads).await;
    r.until(loaded).await;
    r.send(Command::Leave {
        channel: "C1".into(),
    });
    r.until(|v| group_ids(v) == ["C2", "D1"]).await;
}

#[tokio::test(start_paused = true)]
async fn unreads_group_mark_failure_toasts() {
    let r = start().await;
    r.s.fail_marks.store(true, Ordering::SeqCst);
    r.show(ViewKind::Unreads).await;
    r.until(loaded).await;
    r.send(Command::MarkGroupRead {
        channel: "C1".into(),
    });
    let v = r.until(|v| v.toast.is_some()).await;
    assert_eq!(v.toast.as_ref().unwrap().text, "Could not mark as read.");
    assert_eq!(group_ids(&v), ["C2", "D1"]);
}

#[tokio::test(start_paused = true)]
async fn unreads_mark_all_read_empties_view_and_undo_restores() {
    let r = start().await;
    r.show(ViewKind::Unreads).await;
    r.until(loaded).await;
    r.send(Command::MarkAllRead);
    r.until(|v| v.view.is_some() && groups(v).is_empty()).await;
    r.send(Command::UndoMarkAllRead);
    let v = r.until(|v| groups(v).len() == 3).await;
    assert!(groups(&v).iter().all(|g| !g.rows.is_empty()));
}

#[tokio::test(start_paused = true)]
async fn unreads_messages_not_cached() {
    let path = std::env::temp_dir().join(format!("views-test-{}.sqlite", std::process::id()));
    let r = start_with(Shared::default(), store_at(Some(&path))).await;
    r.show(ViewKind::Unreads).await;
    r.until(loaded).await;
    r.settle().await;
    let other = Store::open(&path).unwrap();
    for id in ["C1", "C2", "D1"] {
        let cached: Vec<MessageRecord> = other.latest_messages(id, 100).unwrap();
        assert!(cached.is_empty(), "{id} cached {cached:?}");
    }
    drop(other);
    drop(r);
    for suffix in ["", "-wal", "-shm"] {
        let _ = std::fs::remove_file(format!("{}{suffix}", path.display()));
    }
}
