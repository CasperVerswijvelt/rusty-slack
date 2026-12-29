use super::*;

#[tokio::test(start_paused = true)]
async fn activity_filters_send_types() {
    let r = start().await;
    r.s.feeds.lock().unwrap().clear();
    r.activity(ActivityFilter::All, 3).await;
    r.activity(ActivityFilter::Mentions, 1).await;
    r.activity(ActivityFilter::Threads, 1).await;
    r.activity(ActivityFilter::Reactions, 1).await;
    let v = r.activity(ActivityFilter::All, 3).await;
    assert_eq!(list(&v).unwrap().items.len(), 3);
    let feeds = r.s.feeds.lock().unwrap().clone();
    let types: Vec<&str> = feeds.iter().map(|f| f.0.as_str()).collect();
    // Switching filter loads again.
    assert_eq!(types, [ALL, MENTIONS, "thread_v2", "message_reaction", ALL]);
    assert!(feeds.iter().all(|f| f.1.is_none() && f.2 == 30));
}

#[tokio::test(start_paused = true)]
async fn activity_items_hydrated_with_messages() {
    let r = start().await;
    let v = r.activity(ActivityFilter::All, 3).await;
    let items = &list(&v).unwrap().items;
    let kinds: Vec<ActivityKind> = items.iter().map(|i| i.kind).collect();
    assert_eq!(
        kinds,
        [
            ActivityKind::Mention,
            ActivityKind::Thread,
            ActivityKind::Reaction
        ]
    );
    let m = &items[0];
    // The unknown author is fetched.
    assert_eq!(m.actor.as_deref(), Some("U9"));
    assert_eq!(m.actor_name, "u9");
    assert!(m.actor_avatar.is_some());
    assert_eq!(m.channel, "C1");
    assert_eq!(m.title, "#general");
    assert_eq!(m.ts, T3);
    assert!(m.unread);
    assert!(!m.time_label.is_empty());
    let row = m.message.as_ref().unwrap();
    assert_eq!(row.author, "u9");
    assert!(
        row.spans
            .iter()
            .any(|s| matches!(s, Span::UserMention { is_self: true, .. }))
    );
    let t = &items[1];
    assert_eq!(t.thread_ts.as_deref(), Some(R1));
    assert_eq!(t.unread_replies, 2);
    assert_eq!(t.actor_name, "u1");
    // The reactor, not the author of the message.
    let re = &items[2];
    assert_eq!(re.actor.as_deref(), Some("U2"));
    assert_eq!(re.reaction.as_deref(), Some("tada"));
    assert!(re.message.as_ref().unwrap().is_own);
    // One call per page, grouped by channel.
    let lists = r.s.lists.lock().unwrap().clone();
    let last = lists.last().unwrap();
    assert_eq!(last.len(), 1);
    assert_eq!(last[0].0, "C1");
    let mut ts = last[0].1.clone();
    ts.sort();
    assert_eq!(ts, [T1, T2, T3]);
}

#[tokio::test(start_paused = true)]
async fn a_me_message_previews_with_its_sender() {
    let s = Shared {
        me: true.into(),
        ..Default::default()
    };
    let r = start_with(s).await;
    let v = r.activity(ActivityFilter::All, 3).await;
    let mention = &list(&v).unwrap().items[0];
    assert!(mention.preview.starts_with("u9 hey"), "{}", mention.preview);
    assert!(mention.message.as_ref().unwrap().me);
}

#[tokio::test(start_paused = true)]
async fn activity_mark_read_sends_entry() {
    let r = start().await;
    r.activity(ActivityFilter::All, 3).await;
    r.send(Command::ActivityMarkRead {
        key: KEY_M.into(),
        read: true,
    });
    r.until(|v| unread_of(v, KEY_M) == Some(false)).await;
    r.settle().await;
    let entry = ActivityEntry {
        item_type: "at_user".into(),
        key: KEY_M.into(),
        feed_ts: T3.into(),
    };
    assert_eq!(*r.s.marks.lock().unwrap(), [(vec![entry.clone()], true)]);
    // And back to unread.
    r.send(Command::ActivityMarkRead {
        key: KEY_M.into(),
        read: false,
    });
    r.until(|v| unread_of(v, KEY_M) == Some(true)).await;
    r.settle().await;
    assert_eq!(r.s.marks.lock().unwrap()[1], (vec![entry], false));
}

#[tokio::test(start_paused = true)]
async fn activity_mark_failure_restores_and_toasts() {
    let r = start().await;
    r.s.fail_mark.store(true, Ordering::SeqCst);
    r.activity(ActivityFilter::All, 3).await;
    r.send(Command::ActivityMarkRead {
        key: KEY_M.into(),
        read: true,
    });
    let v = r.until(|v| v.toast.is_some()).await;
    assert_eq!(unread_of(&v, KEY_M), Some(true));
    assert_eq!(
        v.toast.as_ref().unwrap().text,
        "Couldn't mark as read. Slack had a problem. Please try again."
    );
    assert_eq!(v.activity_unread, 2);
}

/// The toast after `KEY_M` was marked read, or `KEY_R` unread, and Slack answered `e`.
async fn mark_toast(e: slack_api::Error, read: bool) -> String {
    let r = start().await;
    *r.s.mark_error.lock().unwrap() = Some(e);
    r.activity(ActivityFilter::All, 3).await;
    let key = if read { KEY_M } else { KEY_R };
    r.send(Command::ActivityMarkRead {
        key: key.into(),
        read,
    });
    let v = r.until(|v| v.toast.is_some()).await;
    assert_eq!(unread_of(&v, key), Some(read), "put back");
    v.toast.as_ref().unwrap().text.clone()
}

fn refused(code: &str) -> slack_api::Error {
    slack_api::Error::Slack { code: code.into() }
}

#[tokio::test(start_paused = true)]
async fn a_refused_mark_says_no_try_again() {
    assert_eq!(
        mark_toast(refused("invalid_arguments"), true).await,
        "Couldn't mark as read. Slack returned an error (invalid_arguments)."
    );
    assert_eq!(
        mark_toast(refused("invalid_arguments"), false).await,
        "Couldn't mark as unread. Slack returned an error (invalid_arguments)."
    );
}

#[tokio::test(start_paused = true)]
async fn a_mark_without_access_says_so() {
    assert_eq!(
        mark_toast(refused("no_permission"), true).await,
        "You don't have permission to mark this as read."
    );
    assert_eq!(
        mark_toast(refused("user_is_restricted"), false).await,
        "Guest accounts can't mark this as unread."
    );
}

#[tokio::test(start_paused = true)]
async fn a_rate_limited_or_failed_mark_offers_a_retry() {
    let rate = slack_api::Error::RateLimited {
        retry_after: Duration::from_secs(5),
    };
    assert_eq!(
        mark_toast(refused("internal_error"), true).await,
        "Couldn't mark as read. Slack had a problem. Please try again."
    );
    for e in [rate, slack_api::Error::Status(503)] {
        assert_eq!(
            mark_toast(e, true).await,
            "Couldn't mark as read. Try again."
        );
    }
}

#[tokio::test(start_paused = true)]
async fn a_mark_with_an_ended_session_signs_out() {
    let r = start().await;
    *r.s.mark_error.lock().unwrap() = Some(slack_api::Error::InvalidAuth);
    r.activity(ActivityFilter::All, 3).await;
    r.send(Command::ActivityMarkRead {
        key: KEY_M.into(),
        read: true,
    });
    let v = r
        .until(|v| v.status == Status::SignedOut { by_user: false })
        .await;
    assert!(v.toast.is_none(), "{:?}", v.toast);
}

#[tokio::test(start_paused = true)]
async fn activity_clear_hides_until_restart() {
    let r = start().await;
    r.activity(ActivityFilter::All, 3).await;
    r.send(Command::ActivityClear { key: KEY_M.into() });
    let v = r.until(|v| item_of(v, KEY_M).is_none()).await;
    assert_eq!(list(&v).unwrap().items.len(), 2);
    r.settle().await;
    let marks = r.s.marks.lock().unwrap().clone();
    assert_eq!(marks.len(), 1);
    assert_eq!(marks[0].0[0].key, KEY_M);
    assert!(marks[0].1);
    // Loading again keeps it hidden.
    r.send(Command::OpenView(ViewKind::Home));
    r.until(|v| v.side.is_none()).await;
    r.activity(ActivityFilter::Mentions, 0).await;
    r.activity(ActivityFilter::All, 2).await;
    // A new run shows it again.
    drop(r);
    let r = start().await;
    let v = r.activity(ActivityFilter::All, 3).await;
    assert!(item_of(&v, KEY_M).is_some());
}

#[tokio::test(start_paused = true)]
async fn activity_badge_counts_unread() {
    let r = start().await;
    // Loaded once after the first sync, without opening the view.
    let v = r.until(|v| v.activity_unread == 2).await;
    assert!(v.side.is_none());
    assert_eq!(r.s.feeds.lock().unwrap()[0].0, ALL);
    r.activity(ActivityFilter::All, 3).await;
    r.send(Command::ActivityMarkRead {
        key: KEY_T.into(),
        read: true,
    });
    r.until(|v| v.activity_unread == 1).await;
    r.send(Command::ActivityClear { key: KEY_M.into() });
    r.until(|v| v.activity_unread == 0).await;
}

#[tokio::test(start_paused = true)]
async fn activity_load_more_uses_cursor() {
    let r = start().await;
    let v = r.activity(ActivityFilter::All, 3).await;
    assert!(list(&v).unwrap().has_more);
    r.s.feeds.lock().unwrap().clear();
    r.send(Command::LoadMoreActivity);
    let v = r
        .until(|v| list(v).is_some_and(|l| l.items.len() == 4))
        .await;
    let l = list(&v).unwrap();
    assert_eq!(l.items[3].key, KEY_M2);
    assert!(l.items[3].message.is_some());
    assert!(!l.has_more);
    assert_eq!(
        *r.s.feeds.lock().unwrap(),
        [(ALL.to_string(), Some("c2".to_string()), 30)]
    );
    // No page left.
    r.send(Command::LoadMoreActivity);
    r.settle().await;
    assert_eq!(r.s.feeds.lock().unwrap().len(), 1);
}

#[tokio::test(start_paused = true)]
async fn open_activity_item_marks_and_opens() {
    let r = start().await;
    r.activity(ActivityFilter::All, 3).await;
    r.send(Command::OpenActivityItem { key: KEY_M.into() });
    let v = r.until(|v| v.selected.as_deref() == Some("C1")).await;
    assert_eq!(v.highlight, Some(("C1".into(), T3.into())));
    // The list stays beside the conversation (D21).
    assert!(list(&v).is_some());
    r.settle().await;
    assert_eq!(r.s.marks.lock().unwrap()[0].0[0].key, KEY_M);
    // A thread item opens its thread pane.
    r.activity(ActivityFilter::All, 3).await;
    r.send(Command::OpenActivityItem { key: KEY_T.into() });
    r.until(|v| v.view.is_none() && v.thread.as_ref().is_some_and(|t| t.root_ts == R1))
        .await;
    r.settle().await;
    let marks = r.s.marks.lock().unwrap().clone();
    assert_eq!(marks.len(), 2);
    assert_eq!(marks[1].0[0].key, KEY_T);
    // Back steps to the list's own entry.
    r.send(Command::Back);
    r.until(|v| {
        v.side
            .as_ref()
            .is_some_and(|d| d.kind == ViewKind::Activity(ActivityFilter::All))
            && v.can_forward
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn thread_marked_event_clears_thread_unread() {
    let r = start().await;
    assert!(r.core.view().top_items[1].bold);
    r.send(Command::OpenView(ViewKind::Threads));
    let unread = |v: &ViewState| {
        v.view
            .as_ref()
            .and_then(|d| d.threads())
            .and_then(|t| t.items.first())
            .map(|i| i.unread)
    };
    r.until(|v| unread(v) == Some(1)).await;
    r.gw.send(GatewayEvent::Event(Event::ThreadMarked {
        channel: "C1".into(),
        thread_ts: R1.into(),
        last_read: Some(T2.into()),
    }))
    .unwrap();
    let v = r.until(|v| unread(v) == Some(0)).await;
    assert!(!v.top_items[1].bold);
    // Marked unread again elsewhere.
    r.gw.send(GatewayEvent::Event(Event::ThreadMarked {
        channel: "C1".into(),
        thread_ts: R1.into(),
        last_read: Some(R1.into()),
    }))
    .unwrap();
    let v = r.until(|v| unread(v) == Some(1)).await;
    assert!(v.top_items[1].bold);
}

#[tokio::test(start_paused = true)]
async fn demo_activity_has_all_kinds() {
    let n = Arc::new(Notify::new());
    let notify = n.clone();
    let core = Core::start_demo_in_runtime(false, DemoWorkspace::Main, chrono_tz::UTC, move || {
        notify.notify_one()
    });
    core.send(Command::OpenView(ViewKind::Activity(ActivityFilter::All)));
    let v = until(&core, &n, |v| {
        list(v).is_some_and(|l| l.items.len() == 6 && l.items.iter().all(|i| i.message.is_some()))
    })
    .await;
    let items = &list(&v).unwrap().items;
    for kind in [
        ActivityKind::Mention,
        ActivityKind::Thread,
        ActivityKind::Reaction,
    ] {
        assert!(items.iter().any(|i| i.kind == kind), "{kind:?} missing");
    }
    assert_eq!(items.iter().filter(|i| i.unread).count(), 3);
    assert!(
        items
            .iter()
            .all(|i| !i.title.is_empty() && !i.actor_name.is_empty())
    );
    assert_eq!(v.activity_unread, 3);
    let key = items.iter().find(|i| i.unread).unwrap().key.clone();
    core.send(Command::ActivityMarkRead { key, read: true });
    let v = until(&core, &n, |v| v.activity_unread == 2).await;
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert!(core.view().toast.is_none(), "{:?}", v.toast);
    // Each filter has its kind.
    core.send(Command::OpenView(ViewKind::Activity(
        ActivityFilter::Reactions,
    )));
    let v = until(&core, &n, |v| {
        list(v).is_some_and(|l| l.filter == ActivityFilter::Reactions && !l.items.is_empty())
            && v.side.as_ref().unwrap().state == ViewStatus::Ready
    })
    .await;
    assert!(
        list(&v)
            .unwrap()
            .items
            .iter()
            .all(|i| i.kind == ActivityKind::Reaction)
    );
}

/// Search results over the list: an item that is not a thread closes them, and Back returns.
#[tokio::test(start_paused = true)]
async fn open_activity_item_over_search_results_closes_them() {
    let r = start().await;
    r.activity(ActivityFilter::All, 3).await;
    r.send(Command::Search {
        query: "x".into(),
        tab: SearchTab::Messages,
        page: 1,
    });
    r.until(|v| v.search.is_some()).await;
    r.send(Command::OpenActivityItem { key: KEY_M.into() });
    r.until(|v| v.search.is_none() && v.selected.as_deref() == Some("C1"))
        .await;
    r.send(Command::Back);
    r.until(|v| v.search.is_some()).await;
}

/// Read, then unread before the answer: a refusal of the first changes nothing, and once it is
/// taken the second goes out.
#[tokio::test(start_paused = true)]
async fn unread_after_read_stays_whatever_the_first_answer() {
    for refuse in [true, false] {
        let r = start().await;
        r.activity(ActivityFilter::All, 3).await;
        let gate = Arc::new(tokio::sync::Semaphore::new(0));
        *r.s.mark_gate.lock().unwrap() = Some(gate.clone());
        *r.s.mark_error.lock().unwrap() = refuse.then(|| refused("internal_error"));
        for read in [true, false] {
            r.send(Command::ActivityMarkRead {
                key: KEY_M.into(),
                read,
            });
            r.until(|v| unread_of(v, KEY_M) == Some(!read)).await;
        }
        gate.add_permits(2);
        r.settle().await;
        let v = r.core.view();
        assert_eq!(unread_of(&v, KEY_M), Some(true));
        assert!(v.toast.is_none(), "{:?}", v.toast);
        let marks: Vec<_> = r.s.marks.lock().unwrap().iter().map(|m| m.1).collect();
        assert_eq!(
            marks,
            if refuse {
                vec![true]
            } else {
                vec![true, false]
            }
        );
    }
}
