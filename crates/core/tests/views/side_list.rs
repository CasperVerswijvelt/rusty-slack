use super::*;

#[tokio::test(start_paused = true)]
async fn side_list_keeps_conversation_open_for_auto_mark() {
    let r = start().await;
    r.open("D1").await;
    let v = r.show_side(ViewKind::Dms).await;
    assert_eq!(v.selected.as_deref(), Some("D1"));
    // Option+Up/Down walk the side list's conversations.
    let dms: Vec<NavTarget> = v
        .side
        .as_ref()
        .unwrap()
        .dms()
        .iter()
        .map(|d| NavTarget::Conversation(d.id.clone()))
        .collect();
    assert_eq!(dms.len(), 3);
    assert_eq!(v.sidebar_order(), dms);
    r.send(Command::WindowFocus(Some(Win::Main)));
    r.send(Command::ViewedLatest {
        channel: "D1".into(),
    });
    tokio::time::sleep(Duration::from_secs(3)).await;
    let marks = r.s.marks.lock().unwrap().clone();
    assert!(marks.iter().any(|m| m.0 == "D1"), "{marks:?}");
    r.until(|v| !row(v, "D1").unread).await;
    // The open conversation's new message is seen: no notification.
    r.gw.send(GatewayEvent::Event(Event::Message {
        channel: "D1".into(),
        message: msg(T6, "U1", "are you there"),
    }))
    .unwrap();
    r.settle().await;
    assert!(r.core.take_notifications().is_empty());
}

#[tokio::test(start_paused = true)]
async fn pane_view_over_side_list_keeps_side() {
    let r = start().await;
    r.open("C1").await;
    r.show_side(ViewKind::Dms).await;
    let v = r.show(ViewKind::Unreads).await;
    assert_eq!(side(&v), Some(ViewKind::Dms));
    // The pane view hides the conversation: nothing auto-marks it.
    r.send(Command::ViewedLatest {
        channel: "C1".into(),
    });
    tokio::time::sleep(Duration::from_secs(3)).await;
    assert!(r.s.marks.lock().unwrap().is_empty());
    // Another side list closes the pane view.
    let v = r.show_side(ViewKind::Activity(ActivityFilter::All)).await;
    assert_eq!(v.selected.as_deref(), Some("C1"));
    // Home closes both.
    r.send(Command::OpenView(ViewKind::Home));
    let v = r.until(|v| v.view.is_none() && v.side.is_none()).await;
    assert_eq!(v.selected.as_deref(), Some("C1"));
}

#[tokio::test(start_paused = true)]
async fn opening_conversation_closes_pane_view_keeps_side() {
    // Half past a minute: the side list is built again when the minute changes.
    slack_core::status::advance_test_clock(90 - chrono::Utc::now().timestamp() % 60);
    let r = start().await;
    r.open("C1").await;
    r.show_side(ViewKind::Dms).await;
    r.show(ViewKind::Threads).await;
    let v = r.open("D2").await;
    assert_eq!(side(&v), Some(ViewKind::Dms));
    assert!(v.view.is_none());
    // The side list is built once until its inputs change.
    let before = v.side.clone().unwrap();
    r.gw.send(GatewayEvent::Event(Event::UserTyping {
        channel: "D2".into(),
        user: "U2".into(),
        thread_ts: None,
    }))
    .unwrap();
    let v = r.until(|v| !v.typing.is_empty()).await;
    assert!(Arc::ptr_eq(&before, v.side.as_ref().unwrap()));
}

#[tokio::test(start_paused = true)]
async fn history_restores_side_list() {
    let r = start().await;
    r.open("C1").await;
    r.show_side(ViewKind::Dms).await;
    r.open("D1").await;
    r.send(Command::OpenView(ViewKind::Home));
    r.until(|v| v.side.is_none()).await;
    // Back to D1 as it was shown: beside the DMs list.
    r.send(Command::Back);
    let v = r.until(|v| side(v) == Some(ViewKind::Dms)).await;
    assert_eq!(v.selected.as_deref(), Some("D1"));
    r.send(Command::Back);
    r.send(Command::Back);
    // C1 was opened beside the channel sidebar.
    let v = r
        .until(|v| v.side.is_none() && v.selected.as_deref() == Some("C1"))
        .await;
    assert!(!v.can_back);
    r.send(Command::Forward);
    let v = r.until(|v| side(v) == Some(ViewKind::Dms)).await;
    assert_eq!(v.selected.as_deref(), Some("C1"));
    assert!(v.view.is_none());
}

/// A search over a side list, closed by hand, leaves history at the place shown: no extra entry,
/// so Back goes to the place before the list and Forward comes back to it.
#[tokio::test(start_paused = true)]
async fn closing_a_search_over_a_side_list_adds_no_entry() {
    for kind in [
        ViewKind::Dms,
        ViewKind::Activity(ActivityFilter::All),
        ViewKind::Later(LaterTab::InProgress),
    ] {
        let r = start().await;
        r.open("C2").await;
        r.open("C1").await;
        r.show_side(kind).await;
        r.send(Command::Search {
            query: "x".into(),
            tab: SearchTab::Messages,
            page: 1,
        });
        r.until(|v| v.search.is_some()).await;
        r.send(Command::CloseSearch);
        let v = r.until(|v| v.search.is_none()).await;
        assert_eq!((side(&v), v.selected.as_deref()), (Some(kind), Some("C1")));
        assert!(v.can_back && !v.can_forward, "{kind:?}");
        r.send(Command::Back);
        let v = r.until(|v| v.side.is_none()).await;
        assert_eq!(v.selected.as_deref(), Some("C1"), "{kind:?}");
        assert!(v.can_back && v.can_forward, "{kind:?}");
        r.send(Command::Back);
        let v = r.until(|v| v.selected.as_deref() == Some("C2")).await;
        assert!(!v.can_back, "{kind:?}");
        r.send(Command::Forward);
        r.send(Command::Forward);
        let v = r.until(|v| side(v) == Some(kind)).await;
        assert!(!v.can_forward, "{kind:?}");
    }
}
