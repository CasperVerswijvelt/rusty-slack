//! Live changes and reloads reach every window that shows them.

use crate::realtime_support::*;
use crate::windows::*;
use slack_api::{DndInfo, ProxyError};

/// C1 in the main window, and `extras` loaded in windows of their own.
pub async fn start_with(f: Fake, gw: UnboundedSender<GatewayEvent>, extras: &[&str]) -> Run {
    let r = start(f, gw).await;
    r.open("C1", 2).await;
    for channel in extras {
        r.send(open(channel));
        r.until(|v| extra(v, channel).is_some_and(|t| !t.is_empty()))
            .await;
        r.settle().await;
    }
    r
}

fn changed(channel: &str, message: Message) -> Event {
    Event::MessageChanged {
        channel: channel.into(),
        message,
    }
}

fn deleted(channel: &str, ts: &str) -> Event {
    Event::MessageDeleted {
        channel: channel.into(),
        ts: ts.into(),
    }
}

/// The texts of the thread beside `c`.
fn said(c: &ConvView) -> Vec<String> {
    texts(&c.thread.as_ref().unwrap().rows)
}

/// Both windows on C1.
pub fn both(v: &ViewState) -> [&ConvView; 2] {
    [&v.open, &v.extra["C1"]]
}

#[tokio::test(start_paused = true)]
async fn events_of_two_conversations_land_in_their_own() {
    let (f, gw) = three();
    let r = start_with(f, gw, &["C2"]).await;
    r.event(new_message("C1", msg(D, "U1", "to one")));
    r.event(new_message("C2", msg(E, "U1", "to two")));
    r.event(changed("C2", msg(D, "U2", "four, edited")));
    r.event(changed("C1", msg(B, "U2", "two, edited")));
    r.event(deleted("C2", C));
    let v = r
        .until(|v| v.messages.len() == 3 && v.extra["C2"].messages[0].ts == D)
        .await;
    assert_eq!(texts(&v.messages), ["one", "two, edited", "to one"]);
    assert_eq!(extra(&v, "C2").unwrap(), ["four, edited", "to two"]);
}

#[tokio::test(start_paused = true)]
async fn one_channel_in_two_windows_changes_once_in_each() {
    let (f, gw) = three();
    let failing = f.post_fail_texts.clone();
    failing.lock().unwrap().insert("mine".into());
    let r = start_with(f, gw, &["C1"]).await;
    let last = |c: &ConvView| texts(&c.messages).last().cloned().unwrap();
    send_in(&r, "C1", send_text("C1", "mine"));
    let v = r
        .until(|v| both(v).iter().all(|c| last(c) == "mine") && row(v, "C1").has_draft)
        .await;
    let local_id = v.extra["C1"].messages[2].local_id.unwrap();
    failing.lock().unwrap().clear();
    send_in(&r, "C1", Command::RetrySend { local_id });
    let sent = posted_ts(0);
    let v = r
        .until(|v| {
            both(v)
                .iter()
                .all(|c| c.messages.last().unwrap().ts == sent)
        })
        .await;
    assert!(both(&v).iter().all(|c| c.messages.len() == 3));

    r.event(new_message("C1", msg(&sent, ME, "mine")));
    r.event(Event::ReactionAdded {
        channel: "C1".into(),
        ts: sent.clone(),
        name: "wave".into(),
        user: "U2".into(),
    });
    r.event(Event::PinAdded {
        channel: "C1".into(),
        ts: Some(sent.clone()),
        created_by: Some("U1".into()),
    });
    r.event(changed("C1", msg(&sent, ME, "mine, edited")));
    let v = r
        .until(|v| both(v).iter().all(|c| last(c) == "mine, edited"))
        .await;
    for c in both(&v) {
        assert_eq!(texts(&c.messages), ["one", "two", "mine, edited"]);
        assert_eq!(c.messages[2].reactions.len(), 1);
        assert_eq!(c.messages[2].reactions[0].count, 1);
        assert!(c.messages[2].pinned_by.is_some());
    }
    r.event(deleted("C1", &sent));
    r.until(|v| both(v).iter().all(|c| c.messages.len() == 2))
        .await;
}

/// The window that never had the message does not get it.
#[tokio::test(start_paused = true)]
async fn a_refused_delete_puts_the_message_back_where_it_was() {
    let (f, gw) = three();
    let lost = f.lost.clone();
    let r = start_with(f, gw, &["C1"]).await;
    send_in(&r, "C1", Command::LoadOlder);
    let v = r.until(|v| v.extra["C1"].messages.len() == 3).await;
    let ts = v.extra["C1"].messages[0].ts.clone();
    lost.store(true, Ordering::SeqCst);
    let channel = "C1".to_string();
    send_in(&r, "C1", Command::Delete { channel, ts });
    let v = r.until(|v| v.toast.is_some()).await;
    assert_eq!(extra(&v, "C1").unwrap(), ["before one", "one", "two"]);
    assert_eq!(texts(&v.messages), ["one", "two"]);
}

#[tokio::test(start_paused = true)]
async fn a_reconnect_fills_the_rows_and_threads_of_every_window() {
    let (f, gw) = three();
    let (history, threads, calls) = (f.history.clone(), f.threads.clone(), f.calls.clone());
    let answers = |replies: &[(&str, &str)]| {
        let page = thread_page((A, "one"), replies);
        threads.lock().unwrap().insert(A.into(), page);
    };
    answers(&[(B, "first")]);
    let r = start_with(f, gw, &["C1", "C2"]).await;
    r.send(thread("C1", A));
    send_in(&r, "C1", thread("C1", A));
    let shown = |v: &ViewState, n| {
        let has = |c: &&ConvView| c.thread.as_ref().is_some_and(|t| t.rows.len() == n);
        both(v).iter().all(has)
    };
    r.until(|v| shown(v, 2)).await;
    r.event(new_message("C1", reply(C, A, "U2", "live")));
    let v = r.until(|v| shown(v, 3)).await;
    for c in both(&v) {
        assert_eq!(said(c), ["one", "first", "live"]);
        assert_eq!(texts(&c.messages), ["one", "two"]);
    }

    let missed = |c: &str, rows: &[(&str, &str, &str)]| {
        let page = page(rows, true);
        history.lock().unwrap().insert(c.into(), page);
    };
    missed("C1", &[(B, "U2", "two"), (D, "U1", "missed one")]);
    missed("C2", &[(D, "U2", "four"), (E, "U1", "missed two")]);
    answers(&[(B, "first"), (C, "live"), (D, "missed")]);
    calls.lock().unwrap().clear();
    reconnect(&r).await;
    let v = r
        .until(|v| shown(v, 4) && v.extra["C2"].messages.len() == 3)
        .await;
    for c in both(&v) {
        assert_eq!(texts(&c.messages), ["one", "two", "missed one"]);
    }
    assert_eq!(extra(&v, "C2").unwrap(), ["three", "four", "missed two"]);
    // Windows on one channel share the answer.
    let mut asked = calls.lock().unwrap().clone();
    asked.retain(|c| c.starts_with("history") || c.starts_with("replies"));
    let want = ["history C1", "history C2", &format!("replies C1 {A}")];
    assert_eq!(asked, want);

    missed(
        "C2",
        &[
            (E, "U1", "missed two"),
            (posted_ts(1).as_str(), "U1", "later"),
        ],
    );
    r.send(Command::Refresh);
    r.until(|v| v.extra["C2"].messages.len() == 4).await;
}

/// The page of a later window does not hide that an earlier one's never came.
#[tokio::test(start_paused = true)]
async fn a_failed_page_is_asked_for_again_though_another_came() {
    let (f, gw) = three();
    let (history, fails) = (f.history.clone(), f.history_fails.clone());
    let fail = |e| fails.lock().unwrap().insert("C1".into(), e);
    let r = start_with(f, gw, &["C2"]).await;
    let missed = page(&[(B, "U2", "two"), (D, "U1", "missed")], true);
    history.lock().unwrap().insert("C1".into(), missed);
    fail(ProxyError::Unreachable.into());
    reconnect(&r).await;
    let v = r.until(|v| v.messages.len() == 3).await;
    assert_eq!(texts(&v.messages), ["one", "two", "missed"]);
    assert_eq!(v.status, Status::Ready);

    // A refresh does not ask again: it says so.
    fail(ProxyError::Unreachable.into());
    r.send(Command::Refresh);
    r.until(|v| v.status == Status::Offline).await;
    r.settle().await;
    assert_eq!(r.core.view().status, Status::Offline);

    // Nor does the other page hide a refusal.
    fail(refused());
    r.send(Command::Refresh);
    let failed = |v: &ViewState| matches!(v.status, Status::Error(_));
    r.until(failed).await;
    r.settle().await;
    assert!(failed(&r.core.view()));

    // A catch-up says so too, and does not ask again: Slack would refuse again.
    r.send(Command::Refresh);
    r.until(|v| v.status == Status::Ready).await;
    fail(refused());
    reconnect(&r).await;
    r.until(failed).await;
    tokio::time::sleep(Duration::from_secs(600)).await;
    assert!(failed(&r.core.view()));
}

fn refused() -> slack_api::Error {
    let code = "internal_error".into();
    slack_api::Error::Slack { code }
}

/// The main window jumps to reply B of thread A, then the other window on C1 opens the thread.
/// Returns what lets each answer go.
async fn ask_twice(r: &Run, gate: &Gate) -> [Arc<Semaphore>; 2] {
    let older = hold_next(gate);
    r.send(Command::JumpToMessage {
        channel: "C1".into(),
        ts: B.into(),
        thread_ts: Some(A.into()),
    });
    r.settle().await;
    let newer = hold_next(gate);
    send_in(r, "C1", thread("C1", A));
    r.settle().await;
    [older, newer]
}

/// An answer counts though a newer request was made, as long as that one has none.
#[tokio::test(start_paused = true)]
async fn a_newer_thread_request_that_fails_drops_nothing() {
    for older_first in [true, false] {
        let (f, gw) = three();
        let answer = thread_page((A, "one"), &[(B, "reply")]);
        f.threads.lock().unwrap().insert(A.into(), answer);
        let (gate, gone) = (f.replies_gate.clone(), f.replies_gone.clone());
        let r = start_with(f, gw, &["C1"]).await;
        let [older, newer] = ask_twice(&r, &gate).await;
        for good in [older_first, !older_first] {
            gone.store(!good, Ordering::SeqCst);
            let answer = if good { &older } else { &newer };
            answer.add_permits(1);
            r.settle().await;
        }
        let v = r.core.view();
        for c in both(&v) {
            assert_eq!(said(c), ["one", "reply"], "older first: {older_first}");
        }
        assert_eq!(v.thread_highlight.as_deref(), Some(B));
        // In the cache too.
        hold(&gate);
        r.send(Command::CloseThread);
        r.until(|v| v.thread.is_none()).await;
        r.send(thread("C1", A));
        let v = r.until(|v| v.thread.is_some()).await;
        assert_eq!(said(&v.open), ["one", "reply"]);
    }
}

/// The newer answer still waits for a name as the older one is dropped.
#[tokio::test(start_paused = true)]
async fn a_dropped_thread_answer_leaves_the_jump_to_the_newer_one() {
    let (f, gw) = three();
    let mut answer = thread_page((A, "one"), &[(B, "reply")]);
    answer.messages[1].user = Some("U77".into());
    f.threads.lock().unwrap().insert(A.into(), answer);
    let (gate, names) = (f.replies_gate.clone(), f.user_gate.clone());
    let r = start_with(f, gw, &["C1"]).await;
    let [older, newer] = ask_twice(&r, &gate).await;
    hold(&names);
    newer.add_permits(1);
    r.settle().await;
    older.add_permits(1);
    r.settle().await;
    release(&names);
    let v = r.until(|v| said(&v.open) == ["one", "reply"]).await;
    assert_eq!(v.thread_highlight.as_deref(), Some(B));
}

/// As for a thread, in either order of the two.
#[tokio::test(start_paused = true)]
async fn a_newer_history_request_that_fails_drops_nothing() {
    for older_first in [true, false] {
        let (f, gw) = three();
        let (history, gate) = (f.history.clone(), f.history_gate.clone());
        let fails = f.history_fails.clone();
        let r = start(f, gw).await;
        r.open("C1", 2).await;
        let answer = page(&[(A, "U1", "one"), (B, "U2", "edited")], true);
        history.lock().unwrap().insert("C1".into(), answer);
        let older = hold_next(&gate);
        r.send(Command::OpenChannel("C1".into()));
        r.settle().await;
        let newer = hold_next(&gate);
        r.send(Command::OpenChannel("C1".into()));
        r.settle().await;
        for good in [older_first, !older_first] {
            if !good {
                fails.lock().unwrap().insert("C1".into(), refused());
            }
            let answer = if good { &older } else { &newer };
            answer.add_permits(1);
            r.settle().await;
        }
        let v = r.core.view();
        assert_eq!(
            texts(&v.messages),
            ["one", "edited"],
            "older first: {older_first}"
        );
        // The failure stays said: newer messages may be missing.
        assert!(
            matches!(v.status, Status::Error(_)),
            "older first: {older_first}"
        );
    }
}

/// A jump that shows the latest messages is a newer answer: a page asked before it is dropped.
#[tokio::test(start_paused = true)]
async fn a_history_page_from_before_a_jump_is_dropped() {
    let (mut f, gw) = three();
    let (old, next) = ("1700000050.000100", "1700000060.000100");
    let around = [
        (
            next,
            page(&[(old, "U1", "old"), (next, "U1", "next")], false),
        ),
        ("", page(&[], false)),
    ];
    for (latest, page) in around {
        f.older.insert(("C1".into(), latest.into()), page);
    }
    let gate = f.history_gate.clone();
    let r = start(f, gw).await;
    r.open("C1", 2).await;
    let older = hold_next(&gate);
    r.send(Command::OpenChannel("C1".into()));
    r.settle().await;
    r.send(Command::JumpToMessage {
        channel: "C1".into(),
        ts: next.into(),
        thread_ts: None,
    });
    let jumped = ["old", "next"];
    r.until(|v| texts(&v.messages) == jumped).await;
    older.add_permits(1);
    r.settle().await;
    assert_eq!(texts(&r.core.view().messages), jumped);
}

/// Both windows ask, and the older answer comes last.
#[tokio::test(start_paused = true)]
async fn the_newer_request_of_either_window_wins() {
    let (f, gw) = three();
    let (history, threads) = (f.history.clone(), f.threads.clone());
    let (pages, replies) = (f.history_gate.clone(), f.replies_gate.clone());
    let gone = thread_page((A, "one"), &[(B, "kept"), (C, "deleted")]);
    let kept = thread_page((A, "one"), &[(B, "kept")]);
    let r = start(f, gw).await;
    r.open("C1", 2).await;
    let older = hold_next(&pages);
    r.send(Command::OpenChannel("C1".into()));
    r.settle().await;
    let newer = hold_next(&pages);
    r.send(open("C1"));
    r.settle().await;
    let answer = |text| {
        let page = page(&[(A, "U1", "one"), (B, "U2", text)], true);
        history.lock().unwrap().insert("C1".into(), page);
    };
    answer("new");
    newer.add_permits(1);
    let new = |v: &ViewState| both(v).iter().all(|c| texts(&c.messages) == ["one", "new"]);
    r.until(new).await;
    answer("old");
    older.add_permits(1);
    r.settle().await;
    assert!(new(&r.core.view()));

    let older = hold_next(&replies);
    r.send(thread("C1", A));
    r.settle().await;
    let newer = hold_next(&replies);
    send_in(&r, "C1", thread("C1", A));
    r.settle().await;
    threads.lock().unwrap().insert(A.into(), kept);
    newer.add_permits(1);
    let new = |v: &ViewState| both(v).iter().all(|c| said(c) == ["one", "kept"]);
    r.until(new).await;
    threads.lock().unwrap().insert(A.into(), gone);
    older.add_permits(1);
    r.settle().await;
    assert!(new(&r.core.view()));
    // Nor in the cache.
    send_in(&r, "C1", Command::CloseThread);
    hold(&replies);
    send_in(&r, "C1", thread("C1", A));
    let v = r.until(|v| v.extra["C1"].thread.is_some()).await;
    assert_eq!(said(&v.extra["C1"]), ["one", "kept"]);
}

#[tokio::test(start_paused = true)]
async fn a_window_not_at_the_latest_takes_nothing_new() {
    let (mut f, gw) = three();
    let (old, next) = ("1700000050.000100", "1700000060.000100");
    let around = [
        (old, page(&[(old, "U1", "old")], false)),
        ("", page(&[(next, "U1", "next")], true)),
    ];
    for (latest, page) in around {
        f.older.insert(("C1".into(), latest.into()), page);
    }
    let history = f.history.clone();
    let r = start_with(f, gw, &["C1"]).await;
    let jump = Command::JumpToMessage {
        channel: "C1".into(),
        ts: old.into(),
        thread_ts: None,
    };
    send_in(&r, "C1", jump);
    let jumped = ["old", "next"];
    r.until(|v| extra(v, "C1").unwrap() == jumped).await;
    r.event(new_message("C1", msg(C, "U1", "live")));
    let v = r.until(|v| v.messages.len() == 3).await;
    assert_eq!(extra(&v, "C1").unwrap(), jumped);
    let latest = page(&[(C, "U1", "live"), (D, "U1", "fetched")], true);
    history.lock().unwrap().insert("C1".into(), latest);
    r.send(Command::Refresh);
    let v = r.until(|v| v.messages.len() == 4).await;
    assert_eq!(extra(&v, "C1").unwrap(), jumped);
}

#[tokio::test(start_paused = true)]
async fn a_dm_in_a_window_follows_its_person() {
    let (f, gw) = three();
    let (boot, out) = (f.boot.clone(), f.out.clone());
    let r = start_with(f, gw, &["D1"]).await;
    r.event(Event::DndUpdatedUser {
        user: "U1".into(),
        info: DndInfo {
            snooze_enabled: true,
            snooze_indefinite: true,
            ..DndInfo::default()
        },
    });
    r.until(|v| v.extra["D1"].dm_notice.is_some()).await;
    // Closed on another device: only the window has it.
    list_open(&boot, "D1", false);
    r.event(Event::ImClose {
        channel: "D1".into(),
    });
    r.send(Command::Refresh);
    r.settle().await;
    reconnect(&r).await;
    r.settle().await;
    let mut sent = out.lock().unwrap();
    let mut last = None;
    while let Ok(frame) = sent.try_recv() {
        last = Some(frame);
    }
    let ids = vec![ME.to_string(), "U1".to_string()];
    assert_eq!(last, Some(OutFrame::PresenceQuery { ids }));
}

/// The main window keeps an archived channel to be read; a window of its own closes.
#[tokio::test(start_paused = true)]
async fn leaving_an_archived_channel_closes_its_window() {
    let (f, gw) = three();
    let r = start_with(f, gw, &[]).await;
    let channel = || "C1".to_string();
    r.event(Event::ChannelArchived {
        channel: channel(),
        archived: true,
    });
    r.until(|v| !has_row(v, "C1")).await;
    r.send(open("C1"));
    r.until(|v| v.extra.contains_key("C1")).await;
    r.event(Event::Left { channel: channel() });
    let v = r.until(|v| v.extra.is_empty()).await;
    assert_eq!(texts(&v.messages), ["one", "two"]);
}
