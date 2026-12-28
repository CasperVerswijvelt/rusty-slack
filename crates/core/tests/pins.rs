//! Pins (D13): pin and unpin with rollback, events from other clients, the pinned list and the
//! "Pinned by" line. A fake source and a channel-fed gateway; paused tokio time, no network.

mod pins_support;

use pins_support::*;
use slack_api::Event;
use slack_core::*;
use std::sync::Arc;
use std::sync::atomic::Ordering;

fn row<'a>(v: &'a ViewState, ts: &str) -> &'a MessageRow {
    v.messages.iter().find(|m| m.ts == ts).expect("the row")
}

/// How many of the loaded messages show "Pinned by".
fn pinned(v: &ViewState) -> usize {
    v.messages.iter().filter(|m| m.pinned_by.is_some()).count()
}

/// Opens C1 and waits for its pins to load.
async fn open_loaded(r: &Run) -> Arc<ViewState> {
    r.open("C1").await;
    while r.s.pins_calls.load(Ordering::SeqCst) == 0 {
        r.settle().await;
    }
    r.settle().await;
    r.core.view()
}

#[tokio::test(start_paused = true)]
async fn toggle_pin_is_optimistic_and_reverts() {
    let s = Shared::plain();
    s.pin_hold.store(true, Ordering::SeqCst);
    s.pin_fail.store(true, Ordering::SeqCst);
    let r = start(s).await;
    let v = open_loaded(&r).await;
    assert_eq!(pinned(&v), 0);
    // The list loads with the open, once.
    assert_eq!(r.s.pins_calls.load(Ordering::SeqCst), 1);

    r.send(Command::TogglePin {
        channel: "C1".into(),
        ts: T1.into(),
    });
    // Shown before Slack answered.
    let v = r.until(|v| pinned(v) == 1).await;
    assert_eq!(row(&v, T1).pinned_by.as_deref(), Some("Pinned by you"));
    assert_eq!(v.toast.as_ref().unwrap().text, "Pinned to #general");
    assert_eq!(*r.s.pin_writes.lock().unwrap(), [(true, T1.to_string())]);

    // Refused: put back, with a toast.
    r.s.pin_release.notify_one();
    let v = r
        .until(|v| {
            pinned(v) == 0
                && v.toast
                    .as_ref()
                    .is_some_and(|t| t.text.starts_with("Could"))
        })
        .await;
    assert_eq!(row(&v, T1).pinned_by, None);
    assert_eq!(
        v.toast.as_ref().unwrap().text,
        "Couldn't pin the message. Slack had a problem. Please try again."
    );
}

#[tokio::test(start_paused = true)]
async fn unpin_reverts_to_pinned_and_dm_toast_names_the_conversation() {
    let s = Shared::plain();
    *s.history.lock().unwrap() = vec![
        msg(T1, "U1", &["C1", "D1"]),
        msg(T2, "U2", &[]),
        msg(T3, "U1", &[]),
        msg(T4, "U2", &[]),
    ];
    *s.pins.lock().unwrap() = vec![pin(msg(T1, "U1", &["C1"]), "U2", 100)];
    s.pin_hold.store(true, Ordering::SeqCst);
    s.pin_fail.store(true, Ordering::SeqCst);
    let r = start(s).await;
    let v = open_loaded(&r).await;
    assert_eq!(pinned(&v), 1);
    assert_eq!(row(&v, T1).pinned_by.as_deref(), Some("Pinned by Bob"));
    r.send(Command::TogglePin {
        channel: "C1".into(),
        ts: T1.into(),
    });
    let v = r.until(|v| pinned(v) == 0).await;
    assert_eq!(row(&v, T1).pinned_by, None);
    assert_eq!(v.toast.as_ref().unwrap().text, "Unpinned from #general");
    r.s.pin_release.notify_one();
    // Back, with its pinner.
    let v = r.until(|v| pinned(v) == 1).await;
    assert_eq!(row(&v, T1).pinned_by.as_deref(), Some("Pinned by Bob"));

    // In a DM the toast says "this conversation".
    r.s.pin_fail.store(false, Ordering::SeqCst);
    r.s.pin_hold.store(false, Ordering::SeqCst);
    r.send(Command::OpenChannel("D1".into()));
    r.until(|v| v.selected.as_deref() == Some("D1") && v.messages.len() == 4)
        .await;
    r.send(Command::TogglePin {
        channel: "D1".into(),
        ts: T1.into(),
    });
    let v = r
        .until(|v| {
            v.toast
                .as_ref()
                .is_some_and(|t| t.text.starts_with("Unpinned"))
        })
        .await;
    assert_eq!(
        v.toast.as_ref().unwrap().text,
        "Unpinned from this conversation"
    );
}

#[tokio::test(start_paused = true)]
async fn pin_event_from_other_client_updates_row_and_count() {
    let r = start(Shared::plain()).await;
    let v = open_loaded(&r).await;
    assert_eq!((pinned(&v), row(&v, T2).pinned_by.clone()), (0, None));
    r.event(Event::PinAdded {
        channel: "C1".into(),
        ts: Some(T2.into()),
        created_by: Some("U1".into()),
    });
    let v = r.until(|v| pinned(v) == 1).await;
    assert_eq!(row(&v, T2).pinned_by.as_deref(), Some("Pinned by Ann"));
    // Another channel's pin changes nothing here.
    r.event(Event::PinAdded {
        channel: "C9".into(),
        ts: Some(T3.into()),
        created_by: Some("U1".into()),
    });
    r.settle().await;
    assert_eq!(pinned(&r.core.view()), 1);
    r.event(Event::PinRemoved {
        channel: "C1".into(),
        ts: Some(T2.into()),
        has_pins: Some(false),
    });
    let v = r.until(|v| pinned(v) == 0).await;
    assert_eq!(row(&v, T2).pinned_by, None);
}

#[tokio::test(start_paused = true)]
async fn pins_list_newest_first() {
    let s = Shared::plain();
    *s.pins.lock().unwrap() = vec![
        pin(msg(T2, "U2", &["C1"]), "U1", 200),
        pin(msg(T4, "U2", &["C1"]), "U0", 400),
        pin(msg(T1, "U1", &["C1"]), "U2", 100),
    ];
    s.list_hold.store(true, Ordering::SeqCst);
    let r = start(s).await;
    r.open("C1").await;
    assert!(r.core.view().pins.is_none(), "not asked for yet");
    r.send(Command::LoadPins {
        channel: "C1".into(),
    });
    let v = r.until(|v| v.pins.is_some()).await;
    let p = v.pins.as_ref().unwrap();
    assert_eq!((p.channel.as_str(), p.status), ("C1", PinsStatus::Loading));
    r.s.list_hold.store(false, Ordering::SeqCst);
    r.s.list_release.notify_waiters();
    let v = r
        .until(|v| {
            v.pins
                .as_ref()
                .is_some_and(|p| p.status == PinsStatus::Ready)
        })
        .await;
    let ts: Vec<_> = v
        .pins
        .as_ref()
        .unwrap()
        .rows
        .iter()
        .map(|m| m.ts.as_str())
        .collect();
    assert_eq!(ts, [T4, T2, T1]);
    // The popover asks again on every open.
    let before = r.s.pins_calls.load(Ordering::SeqCst);
    r.send(Command::LoadPins {
        channel: "C1".into(),
    });
    r.settle().await;
    assert_eq!(r.s.pins_calls.load(Ordering::SeqCst), before + 1);
}

#[tokio::test(start_paused = true)]
async fn pinned_row_label() {
    let s = Shared::default();
    *s.history.lock().unwrap() = vec![
        msg(T1, "U1", &["C1"]),
        msg(T2, "U2", &["C1"]),
        // Pinned here, pinner unknown.
        msg(T3, "U1", &["C1"]),
        // Pinned in another channel only.
        msg(T4, "U2", &["C9"]),
    ];
    *s.pins.lock().unwrap() = vec![
        pin(msg(T1, "U1", &["C1"]), ME, 100),
        pin(msg(T2, "U2", &["C1"]), "U1", 200),
    ];
    let r = start(s).await;
    let v = open_loaded(&r).await;
    let label = |ts| row(&v, ts).pinned_by.clone();
    assert_eq!(label(T1).as_deref(), Some("Pinned by you"));
    assert_eq!(label(T2).as_deref(), Some("Pinned by Ann"));
    assert_eq!(label(T3).as_deref(), Some("Pinned"));
    assert_eq!(label(T4), None);
}

#[tokio::test(start_paused = true)]
async fn pin_change_rebuilds_cached_row() {
    let s = Shared::default();
    *s.history.lock().unwrap() = vec![
        msg(T1, "U1", &["C1"]),
        msg(T2, "U2", &[]),
        msg(T3, "U1", &[]),
        msg(T4, "U2", &[]),
    ];
    *s.pins.lock().unwrap() = vec![pin(msg(T1, "U1", &["C1"]), "U2", 100)];
    s.list_hold.store(true, Ordering::SeqCst);
    let r = start(s).await;
    let v = r.open("C1").await;
    assert_eq!(row(&v, T1).pinned_by.as_deref(), Some("Pinned"));
    // The pins arrive: the message did not change, its cached row still must.
    r.s.list_hold.store(false, Ordering::SeqCst);
    r.s.list_release.notify_waiters();
    let after = r
        .until(|v| row(v, T1).pinned_by.as_deref() == Some("Pinned by Bob"))
        .await;
    assert_eq!(row(&after, T1).pinned_by.as_deref(), Some("Pinned by Bob"));
    assert!(!Arc::ptr_eq(
        v.messages.iter().find(|m| m.ts == T1).unwrap(),
        after.messages.iter().find(|m| m.ts == T1).unwrap()
    ));
    // Unrelated publishes keep the rows.
    r.event(Event::PinAdded {
        channel: "C1".into(),
        ts: Some(T1.into()),
        created_by: Some("U2".into()),
    });
    r.settle().await;
    let same = r.core.view();
    assert!(Arc::ptr_eq(
        after.messages.iter().find(|m| m.ts == T3).unwrap(),
        same.messages.iter().find(|m| m.ts == T3).unwrap()
    ));
}

#[tokio::test(start_paused = true)]
async fn demo_general_has_pins_and_bookmarks_that_change_in_memory() {
    let core = Core::start_demo_in_runtime(false, DemoWorkspace::Main, chrono_tz::UTC, || {});
    let settle = || tokio::time::sleep(std::time::Duration::from_millis(100));
    settle().await;
    core.send(Command::OpenChannel("CDEMOGEN".into()));
    settle().await;
    let v = core.view();
    assert_eq!(pinned(&v), 2);
    assert_eq!(v.bookmarks.len(), 4);
    let by: Vec<_> = v
        .messages
        .iter()
        .filter_map(|m| m.pinned_by.as_deref())
        .collect();
    assert_eq!(by.len(), 2, "{by:?}");
    assert!(by.contains(&"Pinned by you"));
    // Unpin the pinned message of the other user's pin, pin another, add a link.
    let ts = v
        .messages
        .iter()
        .find(|m| m.pinned_by.is_some())
        .unwrap()
        .ts
        .clone();
    core.send(Command::TogglePin {
        channel: "CDEMOGEN".into(),
        ts,
    });
    core.send(Command::Bookmark(BookmarkCommand::Add {
        channel: "CDEMOGEN".into(),
        folder: None,
        title: None,
        link: "https://example.com/new".into(),
        emoji: None,
    }));
    core.send(Command::LoadPins {
        channel: "CDEMOGEN".into(),
    });
    settle().await;
    let v = core.view();
    assert_eq!(pinned(&v), 1);
    assert_eq!(v.pins.as_ref().unwrap().rows.len(), 1);
    assert_eq!(v.bookmarks.len(), 5);
    assert_eq!(v.bookmarks[4].title, "example.com");
}

fn toggle(r: &Run, ts: &str) {
    r.send(Command::TogglePin {
        channel: "C1".into(),
        ts: ts.into(),
    });
}

/// Pin, unpin, pin while the first is on its way: one call says it all, and its refusal ends on
/// what Slack has.
#[tokio::test(start_paused = true)]
async fn pin_unpin_pin_ends_on_the_answer_of_its_one_call() {
    for fail in [true, false] {
        let s = Shared::plain();
        s.pin_hold.store(true, Ordering::SeqCst);
        s.pin_fail.store(fail, Ordering::SeqCst);
        let r = start(s).await;
        open_loaded(&r).await;
        for n in [1, 0, 1] {
            toggle(&r, T1);
            r.until(|v| pinned(v) == n).await;
        }
        r.s.pin_release.notify_one();
        r.settle().await;
        let v = r.core.view();
        assert_eq!(*r.s.pin_writes.lock().unwrap(), [(true, T1.to_string())]);
        assert_eq!(pinned(&v), usize::from(!fail));
        let toast = &v.toast.as_ref().unwrap().text;
        assert_eq!(toast.starts_with("Couldn't pin"), fail, "{toast}");
    }
}

/// A lost answer is no refusal: the list says whether Slack took the pin.
#[tokio::test(start_paused = true)]
async fn a_pin_with_a_lost_answer_is_read_again() {
    for taken in [true, false] {
        let r = start(Shared::plain()).await;
        open_loaded(&r).await;
        r.s.pin_lost.store(true, Ordering::SeqCst);
        if taken {
            *r.s.pins.lock().unwrap() = vec![pin(msg(T1, "U1", &["C1"]), ME, 100)];
        }
        toggle(&r, T1);
        r.settle().await;
        let v = r.core.view();
        assert_eq!(pinned(&v), usize::from(taken));
        let toast = &v.toast.as_ref().unwrap().text;
        assert_eq!(toast.starts_with("Couldn't pin"), !taken, "{toast}");
    }
}

/// While a pin is on its way, another change of the message stores it without the pin.
#[tokio::test(start_paused = true)]
async fn the_cache_has_a_pin_only_once_slack_took_it() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("cache.sqlite");
    let s = Shared::plain();
    s.pin_hold.store(true, Ordering::SeqCst);
    let r = start_with(s, slack_store::Store::open(&path).unwrap()).await;
    open_loaded(&r).await;
    toggle(&r, T1);
    r.until(|v| pinned(v) == 1).await;
    r.event(Event::ReactionAdded {
        channel: "C1".into(),
        ts: T1.into(),
        name: "tada".into(),
        user: "U1".into(),
    });
    r.until(|v| !row(v, T1).reactions.is_empty()).await;
    r.settle().await;
    let stored = || {
        let store = slack_store::Store::open(&path).unwrap();
        let rows = store.latest_messages("C1", 10).unwrap();
        let row = rows.into_iter().find(|m| m.ts == T1).unwrap();
        (row.reactions.len(), row.pinned_to)
    };
    assert_eq!(stored(), (1, Vec::<String>::new()));
    r.s.pin_release.notify_one();
    r.settle().await;
    assert_eq!(stored(), (1, vec!["C1".to_string()]));
}

/// Rows loaded again while a change is on its way show it, so a second click takes it back.
#[tokio::test(start_paused = true)]
async fn a_change_on_its_way_shows_on_rows_loaded_again() {
    let r = start(Shared::plain()).await;
    open_loaded(&r).await;
    r.s.pin_hold.store(true, Ordering::SeqCst);
    let react = || {
        r.send(Command::ToggleReaction {
            channel: "C1".into(),
            ts: T1.into(),
            name: "tada".into(),
        })
    };
    toggle(&r, T1);
    react();
    r.until(|v| pinned(v) == 1 && !row(v, T1).reactions.is_empty())
        .await;
    r.open("D1").await;
    r.open("C1").await;
    r.settle().await;
    let v = r.core.view();
    assert!(row(&v, T1).pinned_by.is_some());
    assert!(row(&v, T1).reactions.iter().any(|p| p.mine));
    toggle(&r, T1);
    react();
    r.settle().await;
    let v = r.core.view();
    assert_eq!(pinned(&v), 0);
    assert!(row(&v, T1).reactions.is_empty());
}

/// A reaction whose answer was lost is asked for by its message, also when that is not loaded.
#[tokio::test(start_paused = true)]
async fn a_lost_reaction_is_read_after_a_switch() {
    let r = start(Shared::plain()).await;
    open_loaded(&r).await;
    r.s.pin_hold.store(true, Ordering::SeqCst);
    *r.s.write_code.lock().unwrap() = Some("503");
    r.send(Command::ToggleReaction {
        channel: "C1".into(),
        ts: T1.into(),
        name: "tada".into(),
    });
    r.until(|v| !row(v, T1).reactions.is_empty()).await;
    r.open("D1").await;
    r.s.pin_release.notify_one();
    let v = r.until(|v| v.toast.is_some()).await;
    // The message Slack has is without it.
    let toast = &v.toast.as_ref().unwrap().text;
    assert!(toast.starts_with("Couldn't add the reaction"), "{toast}");
}

/// Several lost answers in a row ask for the pins at most twice.
#[tokio::test(start_paused = true)]
async fn lost_pins_share_a_read() {
    let r = start(Shared::plain()).await;
    open_loaded(&r).await;
    r.s.pin_lost.store(true, Ordering::SeqCst);
    r.s.list_hold.store(true, Ordering::SeqCst);
    let before = r.s.pins_calls.load(Ordering::SeqCst);
    for ts in [T1, T2, T3, T4] {
        toggle(&r, ts);
    }
    for _ in 0..4 {
        r.settle().await;
        r.s.list_release.notify_one();
    }
    r.settle().await;
    assert_eq!(pinned(&r.core.view()), 0);
    let reads = r.s.pins_calls.load(Ordering::SeqCst) - before;
    assert!(reads <= 2, "{reads}");
}

/// The second demo workspace opens on a channel with two pins: its first view has both lines.
#[tokio::test(start_paused = true)]
async fn a_first_view_has_the_pinned_line() {
    let core = Core::start_demo_in_runtime(
        false,
        DemoWorkspace::Second,
        chrono_tz::Europe::Brussels,
        || {},
    );
    assert_eq!(pinned(&core.view()), 2);
}

/// A live pin or unpin of a cached message that is not loaded is stored: the next open of its
/// channel draws the cache.
#[tokio::test(start_paused = true)]
async fn a_live_pin_of_an_unloaded_message_is_stored() {
    let r = start(Shared::plain()).await;
    r.open("D1").await;
    r.open("C1").await;
    // From here an open shows only what the cache holds.
    r.s.history_down.store(true, Ordering::SeqCst);
    r.event(Event::PinAdded {
        channel: "D1".into(),
        ts: Some(T2.into()),
        created_by: Some("U1".into()),
    });
    r.settle().await;
    let v = r.open("D1").await;
    assert!(row(&v, T2).pinned_by.is_some());
    r.open("C1").await;
    r.event(Event::PinRemoved {
        channel: "D1".into(),
        ts: Some(T2.into()),
        has_pins: Some(false),
    });
    r.settle().await;
    let v = r.open("D1").await;
    assert_eq!(row(&v, T2).pinned_by, None);
}
