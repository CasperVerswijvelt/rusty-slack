use super::*;

#[tokio::test(start_paused = true)]
async fn open_view_and_home_restores_conversation() {
    let r = start().await;
    r.open("C1").await;
    r.send(Command::Search {
        query: "x".into(),
        tab: SearchTab::Messages,
        page: 1,
    });
    r.until(|v| v.search.is_some()).await;
    let v = r.show_side(ViewKind::Dms).await;
    assert!(v.search.is_none(), "a view closes the search");
    assert_eq!(v.selected.as_deref(), Some("C1"));
    // A view the source cannot load shows its error.
    r.show_side(ViewKind::Later(LaterTab::InProgress)).await;
    r.until(|v| {
        v.side
            .as_ref()
            .is_some_and(|d| matches!(d.state, ViewStatus::Error(_)))
    })
    .await;
    r.send(Command::OpenView(ViewKind::Home));
    let v = r.until(|v| v.view.is_none() && v.side.is_none()).await;
    assert_eq!(v.selected.as_deref(), Some("C1"));
    assert_eq!(v.messages.len(), 3);
}

#[tokio::test(start_paused = true)]
async fn view_rebuilt_only_on_input_change() {
    let r = start().await;
    let v = r.show(ViewKind::Unreads).await;
    drop(v);
    let v = r.until(loaded).await;
    let before = v.view.clone().unwrap();
    r.gw.send(GatewayEvent::Event(Event::UserTyping {
        channel: "C1".into(),
        user: "U1".into(),
        thread_ts: None,
    }))
    .unwrap();
    let v = r.until(|v| !v.typing.is_empty()).await;
    assert!(Arc::ptr_eq(&before, v.view.as_ref().unwrap()));
    r.gw.send(GatewayEvent::Event(Event::PresenceChange {
        users: vec!["U1".into()],
        presence: Presence::Away,
    }))
    .unwrap();
    r.settle().await;
    assert!(Arc::ptr_eq(&before, r.core.view().view.as_ref().unwrap()));
    // An input change builds it again.
    r.send(Command::MarkGroupRead {
        channel: "C1".into(),
    });
    let v = r.until(|v| groups(v).len() == 2).await;
    assert!(!Arc::ptr_eq(&before, v.view.as_ref().unwrap()));
}

#[tokio::test(start_paused = true)]
async fn view_open_suppresses_auto_mark() {
    let r = start().await;
    r.open("D1").await;
    r.show(ViewKind::Threads).await;
    r.send(Command::WindowFocus(Some(Win::Main)));
    r.send(Command::ViewedLatest {
        channel: "D1".into(),
    });
    tokio::time::sleep(Duration::from_secs(3)).await;
    assert!(r.s.marks.lock().unwrap().is_empty());
    assert!(row(&r.core.view(), "D1").unread);
    // The hidden conversation is not open: its new message notifies and stays unread.
    r.gw.send(GatewayEvent::Event(Event::Message {
        channel: "D1".into(),
        message: msg(T6, "U1", "are you there"),
    }))
    .unwrap();
    r.settle().await;
    assert_eq!(r.core.take_notifications().len(), 1);
    assert!(row(&r.core.view(), "D1").unread);
}

#[tokio::test(start_paused = true)]
async fn view_switch_records_history() {
    let r = start().await;
    r.open("C1").await;
    r.show(ViewKind::Unreads).await;
    r.show(ViewKind::Threads).await;
    r.send(Command::Back);
    let v = r
        .until(|v| shown(v) == Some(ViewKind::Unreads) && v.can_forward)
        .await;
    assert!(v.can_back);
    r.send(Command::Back);
    let v = r.until(|v| v.view.is_none()).await;
    assert_eq!(v.selected.as_deref(), Some("C1"));
    assert!(!v.can_back);
    r.send(Command::Forward);
    r.until(|v| shown(v) == Some(ViewKind::Unreads)).await;
    // The sidebar order starts with the top group.
    let order = r.core.view().sidebar_order();
    assert_eq!(
        order[..3],
        [
            NavTarget::View(ViewKind::Unreads),
            NavTarget::View(ViewKind::Threads),
            NavTarget::View(ViewKind::Later(LaterTab::InProgress))
        ]
    );
}

#[tokio::test(start_paused = true)]
async fn top_items_bold_from_counts() {
    let s = Shared::default();
    s.threads_unread.store(true, Ordering::SeqCst);
    let r = start_with(s, store_at(None)).await;
    let v = r.core.view();
    let items: Vec<(ViewKind, bool)> = v.top_items.iter().map(|t| (t.kind, t.bold)).collect();
    assert_eq!(
        items,
        [
            (ViewKind::Unreads, true),
            (ViewKind::Threads, true),
            (ViewKind::Later(LaterTab::InProgress), false),
            (ViewKind::Drafts(DraftsTab::Drafts), false),
            (ViewKind::People, false)
        ]
    );
    assert_eq!(v.top_items[1].count, 1);
    // A reconnect's counts say no thread is unread.
    r.s.threads_unread.store(false, Ordering::SeqCst);
    r.gw.send(GatewayEvent::Connected).unwrap();
    r.until(|v| !v.top_items[1].bold).await;
}
