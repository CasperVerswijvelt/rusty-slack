use super::*;

#[tokio::test(start_paused = true)]
async fn threads_unread_first_then_newest() {
    let r = start().await;
    r.show(ViewKind::Threads).await;
    let v = r.until(|v| threads(v).len() == 3).await;
    assert_eq!(
        threads(&v),
        [(R3.into(), 2), (R2.into(), 2), (R1.into(), 0)]
    );
    let list = v.view.as_ref().unwrap().threads().unwrap();
    let item = &list.items[0];
    assert_eq!(item.root().ts, R3);
    // The 2 newest replies.
    let replies: Vec<&str> = item.replies().iter().map(|m| m.ts.as_str()).collect();
    assert_eq!(replies, [T2, T6]);
    assert_eq!(item.title, "#general");
    assert!(list.has_more);
}

#[tokio::test(start_paused = true)]
async fn a_cards_reply_line_names_its_thread_and_shows_the_draft() {
    let r = start().await;
    r.show(ViewKind::Threads).await;
    let v = r.until(|v| threads(v).len() == 3).await;
    let item = &v.view.as_ref().unwrap().threads().unwrap().items[0];
    let named = format!("Reply to {}'s thread in #general", item.root().author);
    let line = item.reply_line("");
    assert_eq!((line.text.as_str(), line.draft), ("Reply...", false));
    assert_eq!(line.label, named);
    let line = item.reply_line("\n first line \nsecond");
    assert_eq!(line.text, "first line");
    assert_eq!(line.label, format!("{named}, draft: first line"));
}

/// Real `getView` threads have no `unread_replies` key: the unread count is the latest replies
/// newer than the root's `last_read`.
#[tokio::test(start_paused = true)]
async fn thread_view_unread_without_unread_replies_key() {
    let s = Shared::default();
    s.no_unread_key.store(true, Ordering::SeqCst);
    let r = start_with(s, store_at(None)).await;
    r.show(ViewKind::Threads).await;
    let v = r.until(|v| threads(v).len() == 3).await;
    // R3 and R2 read up to their root: all 3 latest replies are newer. R1 read up to T5.
    assert_eq!(
        threads(&v),
        [(R3.into(), 3), (R2.into(), 3), (R1.into(), 0)]
    );
}

#[tokio::test(start_paused = true)]
async fn threads_load_more_uses_last_latest_reply() {
    let r = start().await;
    r.show(ViewKind::Threads).await;
    r.until(|v| threads(v).len() == 3).await;
    r.send(Command::LoadMoreThreads);
    let v = r.until(|v| threads(v).len() == 4).await;
    // Paged from the last thread of Slack's page, not of the sorted list.
    // The first is the read at connect, for what you follow.
    let pages = [None, None, Some(T4.into())];
    assert_eq!(*r.s.thread_pages.lock().unwrap(), pages);
    assert!(!v.view.as_ref().unwrap().threads().unwrap().has_more);
    // No page left: nothing more is asked.
    r.send(Command::LoadMoreThreads);
    r.settle().await;
    assert_eq!(r.s.thread_pages.lock().unwrap().len(), 3);
}

#[tokio::test(start_paused = true)]
async fn opening_unread_thread_marks_it() {
    let r = start().await;
    r.show(ViewKind::Threads).await;
    r.until(|v| threads(v).len() == 3).await;
    r.send(Command::OpenThreadFromView {
        channel: "C1".into(),
        ts: R2.into(),
    });
    let v = r
        .until(|v| {
            v.view.is_none()
                && v.selected.as_deref() == Some("C1")
                && v.thread.as_ref().is_some_and(|t| t.root_ts == R2)
        })
        .await;
    assert!(v.thread.is_some());
    r.settle().await;
    assert_eq!(
        *r.s.thread_marks.lock().unwrap(),
        [("C1".into(), R2.into(), T4.into(), true)]
    );
    // A read thread is not marked again.
    r.show(ViewKind::Threads).await;
    r.until(|v| threads(v).contains(&(R2.into(), 0))).await;
    r.send(Command::OpenThreadFromView {
        channel: "C1".into(),
        ts: R1.into(),
    });
    r.until(|v| v.thread.as_ref().is_some_and(|t| t.root_ts == R1))
        .await;
    r.settle().await;
    assert_eq!(r.s.thread_marks.lock().unwrap().len(), 1);
}

#[tokio::test(start_paused = true)]
async fn a_refused_thread_mark_offers_no_retry() {
    let refused = |code: &str| slack_api::Error::Slack { code: code.into() };
    for (e, says) in [
        (
            refused("thread_not_found"),
            "This thread is no longer there.",
        ),
        (
            refused("no_permission"),
            "You don't have permission to mark this as read.",
        ),
        (
            slack_api::Error::Status(503),
            "Couldn't mark the thread as read. Try again.",
        ),
    ] {
        let r = start().await;
        r.show(ViewKind::Threads).await;
        r.until(|v| threads(v).len() == 3).await;
        *r.s.thread_mark_error.lock().unwrap() = Some(e);
        r.send(Command::OpenThreadFromView {
            channel: "C1".into(),
            ts: R2.into(),
        });
        let v = r.until(|v| v.toast.is_some()).await;
        assert_eq!(v.toast.as_ref().unwrap().text, says);
    }
}

/// Your newest message of `D2`, as the cache has it.
fn cached(text: &str, subtype: Option<&str>) -> MessageRecord {
    MessageRecord {
        root: None,
        channel: "D2".into(),
        ts: T3.into(),
        user: Some(ME.into()),
        text: text.into(),
        edited: false,
        reply_count: 0,
        subtype: subtype.map(Into::into),
        author_name: None,
        bot_id: None,
        app_id: None,
        bot: None,
        thread_ts: None,
        latest_reply: None,
        reply_users: Vec::new(),
        reactions: vec![],
        files: vec![],
        files_deleted: false,
        attachments: Vec::new(),
        blocks: Vec::new(),
        pinned_to: Vec::new(),
        rich_text: Vec::new(),
    }
}

#[tokio::test(start_paused = true)]
async fn dms_view_newest_first_with_preview() {
    let store = store_at(None);
    store
        .put_messages("D2", &[cached("cached _hello_", None)])
        .unwrap();
    let r = start_with(Shared::default(), store).await;
    r.show_side(ViewKind::Dms).await;
    let dms = |v: &ViewState| -> Vec<(String, String)> {
        v.side.as_ref().map_or(vec![], |d| {
            d.dms()
                .iter()
                .map(|d| (d.id.clone(), d.preview.clone()))
                .collect()
        })
    };
    let v = r
        .until(|v| dms(v).len() == 3 && dms(v).iter().all(|d| !d.1.is_empty()))
        .await;
    assert_eq!(
        dms(&v),
        [
            ("D2".into(), "You: cached hello".into()),
            ("D1".into(), format!("hello @u1 D1 {T3}")),
            ("G1".into(), format!("hello @u1 G1 {T3}")),
        ]
    );
    let d1 = &v.side.as_ref().unwrap().dms()[1];
    assert!(d1.unread);
    assert_eq!(d1.name, "u1");
    // Cached previews are not fetched; the rest with one message each.
    let mut fetched = r.s.histories.lock().unwrap().clone();
    fetched.sort();
    assert_eq!(fetched, [("D1".into(), 1), ("G1".into(), 1)]);
    // Once per run.
    r.send(Command::OpenView(ViewKind::Home));
    r.until(|v| v.side.is_none()).await;
    r.show_side(ViewKind::Dms).await;
    r.settle().await;
    assert_eq!(r.s.histories.lock().unwrap().len(), 2);
}

#[tokio::test(start_paused = true)]
async fn a_me_message_in_the_dms_list_names_its_sender() {
    let store = store_at(None);
    store
        .put_messages("D2", &[cached("waves", Some("me_message"))])
        .unwrap();
    let r = start_with(Shared::default(), store).await;
    r.show_side(ViewKind::Dms).await;
    let preview = format!("{} waves", ME.to_lowercase());
    r.until(|v| (v.side.as_ref()).is_some_and(|d| d.dms().iter().any(|d| d.preview == preview)))
        .await;
}

#[tokio::test(start_paused = true)]
async fn demo_views_have_data() {
    let n = Arc::new(Notify::new());
    let notify = n.clone();
    let core = Core::start_demo_in_runtime(false, DemoWorkspace::Main, chrono_tz::UTC, move || {
        notify.notify_one()
    });
    core.send(Command::OpenView(ViewKind::Unreads));
    let v = until(&core, &n, loaded).await;
    let g = groups(&v);
    let channels = g
        .iter()
        .filter(|g| g.kind == ChannelKind::Channel || g.kind == ChannelKind::PrivateChannel)
        .count();
    assert!(channels >= 3, "{g:?}");
    assert!(g.iter().any(|g| g.mentions > 0));
    assert!(g.iter().all(|g| !g.rows.is_empty()));

    core.send(Command::OpenView(ViewKind::Threads));
    let v = until(&core, &n, |v| {
        v.view
            .as_ref()
            .and_then(|d| d.threads())
            .is_some_and(|t| t.items.len() == 3)
    })
    .await;
    let unread = threads(&v).iter().filter(|t| t.1 > 0).count();
    assert_eq!(unread, 2);

    core.send(Command::OpenView(ViewKind::Dms));
    let v = until(&core, &n, |v| {
        v.side.as_ref().is_some_and(|d| {
            d.kind == ViewKind::Dms
                && !d.dms().is_empty()
                // One demo group message was never written in.
                && d.dms().iter().all(|r| !r.preview.is_empty() || r.id == "GDEMONEW")
        })
    })
    .await;
    assert!(v.side.as_ref().unwrap().dms().len() >= 3);
}
