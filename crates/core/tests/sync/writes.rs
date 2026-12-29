//! Writes and mark read.

use crate::sync_support::*;
use slack_core::*;
use slack_store::Store;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::Semaphore;

// Writes and mark read (T3b).

#[test]
fn send_shows_pending_then_sent_row() {
    let gate = Arc::new(Semaphore::new(0));
    let mut f = writes_fake();
    f.write_gate = Some(gate.clone());
    let writes = writes_of(&f);
    let (core, rx) = ready_on(Store::open_in_memory().unwrap(), f, "C1", 2);

    core.send(send("C1", "  a < b & <@U1>  "));
    let v = wait_for(&core, &rx, |v| v.messages.len() == 3);
    let row = last_row(&v);
    assert_eq!(row.send_state, SendState::Pending);
    assert!(row.local_id.is_some());
    assert!(row.is_own);
    assert_eq!(
        v.last_own_ts.as_deref(),
        Some(MINE),
        "pending is not sent yet"
    );

    gate.add_permits(1);
    let v = wait_for(&core, &rx, |v| last_row(v).send_state == SendState::Sent);
    assert_eq!(v.messages.len(), 3);
    let row = last_row(&v);
    assert_eq!(row.ts, posted_ts(0));
    assert_eq!(row.local_id, None);
    assert_eq!(
        *writes.lock().unwrap(),
        ["post C1 - false a &lt; b &amp; <@U1>"]
    );
}

#[test]
fn send_failure_marks_failed_and_retry_resends() {
    let f = writes_fake();
    f.write_errors.lock().unwrap().insert("post");
    let errors = f.write_errors.clone();
    let writes = writes_of(&f);
    let (core, rx) = ready_on(Store::open_in_memory().unwrap(), f, "C1", 2);

    core.send(send("C1", "hi"));
    let v = wait_for(&core, &rx, |v| {
        v.messages.len() == 3 && last_row(v).send_state == SendState::Failed
    });
    assert_eq!(
        v.status,
        Status::Ready,
        "a failed send shows on its row only"
    );
    let id = last_row(&v).local_id.unwrap();
    // Said once, and not as an arriving message.
    assert_eq!(core.take_announcement(), None);
    assert_eq!(core.take_send_failure(), Some(SEND_FAILED));
    assert_eq!(core.take_send_failure(), None);

    errors.lock().unwrap().clear();
    core.send(Command::RetrySend { local_id: id });
    let v = wait_for(&core, &rx, |v| last_row(v).send_state == SendState::Sent);
    assert_eq!(v.messages.len(), 3);
    assert_eq!(last_row(&v).ts, posted_ts(0));
    assert_eq!(writes.lock().unwrap().len(), 2);
}

#[test]
fn discard_failed_removes_row() {
    let f = writes_fake();
    f.write_errors.lock().unwrap().insert("post");
    let (core, rx) = ready_on(Store::open_in_memory().unwrap(), f, "C1", 2);
    core.send(send("C1", "hi"));
    let v = wait_for(&core, &rx, |v| last_row(v).send_state == SendState::Failed);
    let id = last_row(&v).local_id.unwrap();
    core.send(Command::DiscardFailed { local_id: id });
    let v = wait_for(&core, &rx, |v| v.messages.len() == 2);
    assert_eq!(texts(&v), ["hello", "mine"]);
}

#[test]
fn blank_text_is_not_sent() {
    let f = writes_fake();
    let writes = writes_of(&f);
    let (core, rx) = ready_on(Store::open_in_memory().unwrap(), f, "C1", 2);
    core.send(send("C1", " \n\t "));
    core.send(send("C404", "not in the sidebar"));
    settle(&core, &rx);
    assert!(writes.lock().unwrap().is_empty());
    assert!(core.view().messages.iter().all(|r| r.local_id.is_none()));
}

#[test]
fn thread_reply_with_broadcast_passes_reply_broadcast() {
    let gate = Arc::new(Semaphore::new(0));
    let mut f = writes_fake();
    f.write_gate = Some(gate.clone());
    f.threads.insert(
        HELLO.into(),
        vec![thread_page(
            HELLO,
            &[("1700000150.000100", "U2", "one")],
            None,
        )],
    );
    let writes = writes_of(&f);
    let (core, rx) = ready_on(Store::open_in_memory().unwrap(), f, "C1", 2);
    core.send(Command::OpenThread {
        channel: "C1".into(),
        ts: HELLO.into(),
    });
    wait_for(&core, &rx, |v| {
        v.thread.as_ref().is_some_and(|t| t.rows.len() == 2)
    });

    core.send(Command::Send {
        channel: "C1".into(),
        thread_ts: Some(HELLO.into()),
        text: "reply".into(),
        broadcast: true,
    });
    let v = wait_for(&core, &rx, |v| {
        v.thread.as_ref().is_some_and(|t| t.rows.len() == 3)
    });
    let t = v.thread.as_ref().unwrap();
    assert_eq!(t.rows[2].send_state, SendState::Pending);
    assert_eq!(
        v.messages.len(),
        2,
        "pending replies show in the thread only"
    );

    gate.add_permits(1);
    let v = wait_for(&core, &rx, |v| {
        v.thread
            .as_ref()
            .is_some_and(|t| t.rows[2].send_state == SendState::Sent)
    });
    assert_eq!(
        *writes.lock().unwrap(),
        [format!("post C1 {HELLO} true reply")]
    );
    let t = v.thread.as_ref().unwrap();
    assert_eq!(t.rows[2].ts, posted_ts(0));
    assert_eq!(t.last_own_ts, Some(posted_ts(0)));
    // The broadcast also shows in the channel.
    assert_eq!(v.messages.len(), 3);
    assert!(last_row(&v).broadcast);
}

#[test]
fn edit_updates_row_and_reverts_on_error() {
    let gate = Arc::new(Semaphore::new(0));
    let mut f = writes_fake();
    f.write_gate = Some(gate.clone());
    let writes = writes_of(&f);
    let errors = f.write_errors.clone();
    let (core, rx) = ready_on(Store::open_in_memory().unwrap(), f, "C1", 2);

    let edit = |text: &str| Command::Edit {
        channel: "C1".into(),
        ts: MINE.into(),
        text: text.into(),
    };
    core.send(edit("fixed & done"));
    let v = wait_for(&core, &rx, |v| v.messages[1].edited);
    assert_eq!(texts(&v)[1], "fixed & done");
    gate.add_permits(1);
    wait_for(&core, &rx, |_| writes.lock().unwrap().len() == 1);
    assert_eq!(
        writes.lock().unwrap()[0],
        format!("update C1 {MINE} fixed &amp; done")
    );

    errors.lock().unwrap().insert("update");
    core.send(edit("again"));
    wait_for(&core, &rx, |v| texts(v)[1] == "again");
    gate.add_permits(1);
    let v = wait_for(&core, &rx, |v| texts(v)[1] == "fixed & done");
    assert!(v.messages[1].edited);
    assert_eq!(v.status, Status::Ready);
}

#[test]
fn delete_removes_row_and_restores_on_error() {
    let gate = Arc::new(Semaphore::new(0));
    let mut f = writes_fake();
    f.write_gate = Some(gate.clone());
    f.write_errors.lock().unwrap().insert("delete");
    let (core, rx) = ready_on(Store::open_in_memory().unwrap(), f, "C1", 2);
    core.send(Command::Delete {
        channel: "C1".into(),
        ts: HELLO.into(),
    });
    let v = wait_for(&core, &rx, |v| v.messages.len() == 1);
    assert_eq!(texts(&v), ["mine"]);
    gate.add_permits(1);
    let v = wait_for(&core, &rx, |v| v.messages.len() == 2);
    assert_eq!(texts(&v), ["hello", "mine"]);
    assert_eq!(v.messages[0].reactions.len(), 1);
    assert_eq!(v.status, Status::Ready);
}

#[test]
fn delete_writes_store_only_after_success() {
    let (_tmp, store, path) = file_store();
    let gate = Arc::new(Semaphore::new(0));
    let mut f = writes_fake();
    f.write_gate = Some(gate.clone());
    let writes = writes_of(&f);
    let (core, rx) = ready_on(store, f, "C1", 2);
    let cached = || -> Vec<String> {
        let store = Store::open(&path).unwrap();
        let msgs = store.latest_messages("C1", 10).unwrap();
        msgs.into_iter().map(|m| m.ts).collect()
    };
    assert_eq!(cached(), [HELLO, MINE]);

    core.send(Command::Delete {
        channel: "C1".into(),
        ts: MINE.into(),
    });
    wait_for(&core, &rx, |v| v.messages.len() == 1);
    // The call is recorded after the publish that hid the row: no publish follows it.
    let deadline = Instant::now() + Duration::from_secs(10);
    while writes.lock().unwrap().is_empty() {
        assert!(Instant::now() < deadline, "delete never called");
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(
        cached(),
        [HELLO, MINE],
        "not stored while Slack has not confirmed"
    );

    gate.add_permits(1);
    let deadline = Instant::now() + Duration::from_secs(10);
    while cached().len() == 2 {
        let left = deadline.saturating_duration_since(Instant::now());
        rx.recv_timeout(left).expect("the delete is stored");
    }
    assert_eq!(cached(), [HELLO]);
    drop(core);
}

/// Search gives `thumbsup`; the reaction on the message is `+1`.
#[test]
fn an_alias_toggles_the_same_pill() {
    let f = writes_fake();
    let writes = writes_of(&f);
    let (core, rx) = ready_on(Store::open_in_memory().unwrap(), f, "C1", 2);
    let toggle = |name: &str| Command::ToggleReaction {
        channel: "C1".into(),
        ts: HELLO.into(),
        name: name.into(),
    };
    core.send(toggle("+1"));
    wait_for(&core, &rx, |v| v.messages[0].reactions[0].count == 2);
    // Sent before it is taken back: an add not sent yet is dropped, with no call.
    wait_for(&core, &rx, |_| writes.lock().unwrap().len() == 1);
    core.send(toggle("thumbsup"));
    let v = wait_for(&core, &rx, |v| !v.messages[0].reactions[0].mine);
    assert_eq!(v.messages[0].reactions.len(), 1);
    assert_eq!(v.messages[0].reactions[0].count, 1);
    wait_for(&core, &rx, |_| writes.lock().unwrap().len() == 2);
    let calls = writes.lock().unwrap().clone();
    assert!(!calls.iter().any(|c| c.contains("thumbsup")), "{calls:?}");
}

#[test]
fn toggle_reaction_adds_then_removes_own() {
    let f = writes_fake();
    let writes = writes_of(&f);
    let (core, rx) = ready_on(Store::open_in_memory().unwrap(), f, "C1", 2);
    let toggle = |name: &str| Command::ToggleReaction {
        channel: "C1".into(),
        ts: HELLO.into(),
        name: name.into(),
    };
    let pills = |v: &ViewState| -> Vec<(String, u32, bool)> {
        v.messages[0]
            .reactions
            .iter()
            .map(|r| (r.emoji.name.clone(), r.count, r.mine))
            .collect()
    };

    core.send(toggle("+1"));
    let v = wait_for(&core, &rx, |v| v.messages[0].reactions[0].count == 2);
    assert_eq!(pills(&v), [("+1".to_string(), 2, true)]);
    core.send(toggle("tada"));
    let v = wait_for(&core, &rx, |v| v.messages[0].reactions.len() == 2);
    assert_eq!(pills(&v)[1], ("tada".to_string(), 1, true));
    // Both sent before they are taken back: an add not sent yet is dropped, with no call.
    wait_for(&core, &rx, |_| writes.lock().unwrap().len() == 2);

    core.send(toggle("+1"));
    core.send(toggle("tada"));
    let v = wait_for(&core, &rx, |v| v.messages[0].reactions.len() == 1);
    assert_eq!(pills(&v), [("+1".to_string(), 1, false)]);
    wait_for(&core, &rx, |_| writes.lock().unwrap().len() == 4);
    let mut w = writes.lock().unwrap().clone();
    w.sort();
    assert_eq!(
        w,
        [
            format!("react C1 {HELLO} +1"),
            format!("react C1 {HELLO} tada"),
            format!("unreact C1 {HELLO} +1"),
            format!("unreact C1 {HELLO} tada"),
        ]
    );
}

fn c2_row(v: &ViewState) -> ChannelRow {
    v.sections[0]
        .rows
        .iter()
        .find(|r| r.id == "C2")
        .unwrap()
        .clone()
}

#[test]
fn mark_read_marks_latest_and_clears_unread() {
    let (_tmp, store, path) = file_store();
    let mut f = writes_fake();
    // C2 is unread with 2 mentions (see `fake`).
    f.history.insert(
        "C2".into(),
        page(
            &[
                ("1700000400.000100", "U1", "a"),
                ("1700000500.000100", "U2", "b"),
            ],
            false,
        ),
    );
    let writes = writes_of(&f);
    let (core, rx) = ready_on(store, f, "C2", 2);
    let row = c2_row(&core.view());
    assert!(row.unread);
    assert_eq!(row.mentions, 2);

    core.send(Command::MarkRead {
        channel: "C2".into(),
    });
    let v = wait_for(&core, &rx, |v| !c2_row(v).unread);
    assert_eq!(c2_row(&v).mentions, 0);
    let deadline = Instant::now() + Duration::from_secs(10);
    let stored = || {
        Store::open(&path)
            .unwrap()
            .conversations()
            .unwrap()
            .into_iter()
            .find(|c| c.id == "C2")
            .unwrap()
    };
    while stored().last_read.is_none() {
        let left = deadline.saturating_duration_since(Instant::now());
        rx.recv_timeout(left).expect("the cursor is stored");
    }
    let c = stored();
    assert_eq!(c.last_read.as_deref(), Some("1700000500.000100"));
    assert!(!c.unread);
    assert_eq!(c.mentions, 0);
    assert_eq!(*writes.lock().unwrap(), ["mark C2 1700000500.000100"]);

    // Already read: Esc again sends nothing.
    core.send(Command::MarkRead {
        channel: "C2".into(),
    });
    core.send(Command::OpenChannel("C1".into()));
    wait_for(&core, &rx, |v| v.selected.as_deref() == Some("C1"));
    assert_eq!(writes.lock().unwrap().len(), 1);
    drop(core);
}

#[test]
fn last_own_ts_is_latest_own_sent_message() {
    let f = writes_fake();
    f.write_errors.lock().unwrap().insert("post");
    let errors = f.write_errors.clone();
    let (core, rx) = ready_on(Store::open_in_memory().unwrap(), f, "C1", 2);
    assert_eq!(core.view().last_own_ts.as_deref(), Some(MINE));
    core.send(send("C1", "lost"));
    let v = wait_for(&core, &rx, |v| last_row(v).send_state == SendState::Failed);
    assert_eq!(
        v.last_own_ts.as_deref(),
        Some(MINE),
        "a failed row is not editable"
    );
    errors.lock().unwrap().clear();
    core.send(send("C1", "kept"));
    let v = wait_for(&core, &rx, |v| {
        v.messages.len() == 4 && v.last_own_ts.as_deref() != Some(MINE)
    });
    assert_eq!(v.last_own_ts, Some(posted_ts(0)));
}

#[test]
fn failed_send_survives_channel_switch() {
    let f = writes_fake();
    f.write_errors.lock().unwrap().insert("post");
    let history_now = f.history_now.clone();
    let (core, rx) = ready_on(Store::open_in_memory().unwrap(), f, "C1", 2);
    core.send(send("C1", "only copy"));
    wait_for(&core, &rx, |v| last_row(v).send_state == SendState::Failed);
    open(&core, &rx, "C2", 0);
    // Meanwhile a new message came in: the refetch merges, the failed row stays last.
    history_now.lock().unwrap().insert(
        "C1".into(),
        page(
            &[
                (HELLO, "U1", "hello"),
                (MINE, "U0", "mine"),
                ("1700000300.000100", "U2", "new"),
            ],
            false,
        ),
    );
    core.send(Command::OpenChannel("C1".into()));
    let v = wait_for(&core, &rx, |v| {
        v.selected.as_deref() == Some("C1") && v.messages.len() == 4
    });
    assert_eq!(texts(&v), ["hello", "mine", "new", "only copy"]);
    assert_eq!(last_row(&v).send_state, SendState::Failed);
}

#[test]
fn switching_channel_closes_thread() {
    let mut f = writes_fake();
    f.threads
        .insert(HELLO.into(), vec![thread_page(HELLO, &[], None)]);
    let (core, rx) = ready_on(Store::open_in_memory().unwrap(), f, "C1", 2);
    core.send(Command::OpenThread {
        channel: "C1".into(),
        ts: HELLO.into(),
    });
    wait_for(&core, &rx, |v| v.thread.is_some());
    // Opening the same conversation again keeps it.
    core.send(Command::OpenChannel("C1".into()));
    core.send(Command::OpenChannel("C2".into()));
    let v = wait_for(&core, &rx, |v| v.selected.as_deref() == Some("C2"));
    assert!(v.thread.is_none());
}

#[test]
fn demo_writes_apply_locally() {
    let (core, rx) = start_demo();
    let general = demo_id(&core.view(), "general");
    let random = demo_id(&core.view(), "random");
    core.send(Command::OpenChannel(general.clone()));
    let v = wait_for(&core, &rx, |v| {
        v.selected.as_deref() == Some(&general) && !v.messages.is_empty()
    });
    let n = v.messages.len();

    core.send(send(&general, "hello demo"));
    let v = wait_for(&core, &rx, |v| {
        v.messages.len() == n + 1 && last_row(v).send_state == SendState::Sent
    });
    let ts = last_row(&v).ts.clone();
    assert!(last_row(&v).is_own);
    core.send(Command::Edit {
        channel: general.clone(),
        ts: ts.clone(),
        text: "edited demo".into(),
    });
    core.send(Command::ToggleReaction {
        channel: general.clone(),
        ts: ts.clone(),
        name: "tada".into(),
    });
    core.send(Command::MarkRead {
        channel: random.clone(),
    });
    let unread = |v: &ViewState, id: &str| {
        v.sections
            .iter()
            .flat_map(|s| &s.rows)
            .any(|r| r.id == id && r.unread)
    };
    wait_for(&core, &rx, |v| !unread(v, &random));

    // Reopening refetches from the demo source: the writes are in it.
    core.send(Command::OpenChannel(random.clone()));
    wait_for(&core, &rx, |v| v.selected.as_deref() == Some(&random));
    core.send(Command::OpenChannel(general.clone()));
    let v = wait_for(&core, &rx, |v| {
        v.selected.as_deref() == Some(&general) && v.messages.last().is_some_and(|r| r.ts == ts)
    });
    let row = last_row(&v);
    assert!(row.edited);
    assert_eq!(row.reactions.len(), 1);
    assert!(row.reactions[0].mine);

    let n = v.messages.len();
    core.send(Command::Delete {
        channel: general.clone(),
        ts: ts.clone(),
    });
    let v = wait_for(&core, &rx, |v| v.messages.len() == n - 1);
    assert!(v.messages.iter().all(|r| r.ts != ts));
}

// Paused tokio time: the core runs on the test's runtime.

fn start_here(store: Store, f: Fake) -> (Core, Arc<tokio::sync::Notify>) {
    let n = Arc::new(tokio::sync::Notify::new());
    let notify = n.clone();
    let core = Core::start_in_runtime(
        store,
        f,
        chrono_tz::Europe::Brussels,
        MediaOptions::default(),
        move || notify.notify_one(),
    );
    (core, n)
}

async fn wait_until(
    core: &Core,
    n: &tokio::sync::Notify,
    pred: impl Fn(&ViewState) -> bool,
) -> Arc<ViewState> {
    let wait = async {
        loop {
            let v = core.view();
            if pred(&v) {
                return v;
            }
            n.notified().await;
        }
    };
    match tokio::time::timeout(Duration::from_secs(60), wait).await {
        Ok(v) => v,
        Err(_) => panic!("no matching publish; last view: {:?}", core.view()),
    }
}

fn c1_unread(v: &ViewState) -> bool {
    v.sections[0].rows.iter().any(|r| r.id == "C1" && r.unread)
}

#[tokio::test(start_paused = true)]
async fn viewed_latest_marks_once_after_delay() {
    let f = unread_fake("1700000100.000100");
    let writes = writes_of(&f);
    let history_now = f.history_now.clone();
    let (core, n) = start_here(Store::open_in_memory().unwrap(), f);
    wait_until(&core, &n, |v| v.status == Status::Ready).await;
    core.send(Command::OpenChannel("C1".into()));
    wait_until(&core, &n, |v| v.messages.len() == 3).await;
    assert!(c1_unread(&core.view()));

    let viewed = || Command::ViewedLatest {
        channel: "C1".into(),
    };
    let ms = |n| tokio::time::sleep(Duration::from_millis(n));
    core.send(viewed());
    ms(500).await;
    core.send(viewed());
    ms(400).await;
    assert!(writes.lock().unwrap().is_empty(), "not before 1 s");
    ms(200).await;
    assert_eq!(*writes.lock().unwrap(), ["mark C1 1700000300.000100"]);
    assert!(!c1_unread(&core.view()));

    // Once per latest ts.
    core.send(viewed());
    ms(2000).await;
    assert_eq!(writes.lock().unwrap().len(), 1);

    // A newer message is marked again after its own delay.
    history_now.lock().unwrap().insert(
        "C1".into(),
        page(
            &[
                ("1700000100.000100", "U1", "read"),
                ("1700000200.000100", "U2", "new"),
                ("1700000300.000100", "U1", "newer"),
                ("1700000400.000100", "U2", "newest"),
            ],
            false,
        ),
    );
    core.send(Command::Refresh);
    wait_until(&core, &n, |v| v.messages.len() == 4).await;
    core.send(viewed());
    ms(900).await;
    assert_eq!(writes.lock().unwrap().len(), 1);
    ms(200).await;
    assert_eq!(writes.lock().unwrap()[1], "mark C1 1700000400.000100");
}

#[tokio::test(start_paused = true)]
async fn viewed_latest_skips_when_already_read() {
    let f = unread_fake("1700000300.000100");
    let writes = writes_of(&f);
    let (core, n) = start_here(Store::open_in_memory().unwrap(), f);
    wait_until(&core, &n, |v| v.status == Status::Ready).await;
    core.send(Command::OpenChannel("C1".into()));
    wait_until(&core, &n, |v| v.messages.len() == 3).await;
    core.send(Command::ViewedLatest {
        channel: "C1".into(),
    });
    // Another conversation than the open one is never marked by viewing.
    core.send(Command::ViewedLatest {
        channel: "C2".into(),
    });
    tokio::time::sleep(Duration::from_secs(5)).await;
    assert!(writes.lock().unwrap().is_empty());
}

#[test]
fn toggle_reaction_reverts_on_error() {
    let gate = Arc::new(Semaphore::new(0));
    let mut f = writes_fake();
    f.write_gate = Some(gate.clone());
    let errors = f.write_errors.clone();
    let writes = writes_of(&f);
    let (core, rx) = ready_on(Store::open_in_memory().unwrap(), f, "C1", 2);
    let pills = |v: &ViewState| -> Vec<(String, u32, bool)> {
        v.messages[0]
            .reactions
            .iter()
            .map(|r| (r.emoji.name.clone(), r.count, r.mine))
            .collect()
    };
    let toggle = |name: &str| {
        core.send(Command::ToggleReaction {
            channel: "C1".into(),
            ts: HELLO.into(),
            name: name.into(),
        })
    };
    toggle("+1");
    gate.add_permits(1);
    wait_for(&core, &rx, |v| pills(v) == [("+1".to_string(), 2, true)]);
    // Sent before it is taken back: an add not sent yet is dropped, with no call.
    wait_for(&core, &rx, |_| writes.lock().unwrap().len() == 1);

    // Two toggles in flight: taking back +1 fails, adding tada succeeds. Whatever order they
    // finish in, the failure undoes only its own toggle.
    errors.lock().unwrap().insert("unreact");
    toggle("+1");
    toggle("tada");
    wait_for(&core, &rx, |v| {
        pills(v) == [("+1".to_string(), 1, false), ("tada".to_string(), 1, true)]
    });
    gate.add_permits(2);
    let v = wait_for(&core, &rx, |v| v.toast.is_some() && pills(v)[0].1 == 2);
    assert_eq!(v.status, Status::Ready);
    assert_eq!(
        pills(&v),
        [("+1".to_string(), 2, true), ("tada".to_string(), 1, true)]
    );
}

#[test]
fn mark_read_error_toasts() {
    let gate = Arc::new(Semaphore::new(0));
    let mut f = writes_fake();
    f.write_gate = Some(gate.clone());
    f.write_errors.lock().unwrap().insert("mark");
    f.history.insert(
        "C2".into(),
        page(&[("1700000500.000100", "U2", "b")], false),
    );
    let (core, rx) = ready_on(Store::open_in_memory().unwrap(), f, "C2", 1);
    core.send(Command::MarkRead {
        channel: "C2".into(),
    });
    wait_for(&core, &rx, |v| !c2_row(v).unread);
    gate.add_permits(1);
    // Shown as marked until the next server value; the failure is a toast.
    let v = wait_for(&core, &rx, |v| v.toast.is_some());
    assert_eq!(
        v.toast.as_ref().unwrap().text,
        "Couldn't mark as read. Slack returned an error (cant_do_that)."
    );
    assert!(!c2_row(&v).unread);
    assert!(!matches!(v.status, Status::Error(_)), "{:?}", v.status);
}

/// `+:emoji:`: your own reaction stays, and nothing goes to Slack for it.
#[test]
fn add_reaction_never_takes_one_off() {
    let f = writes_fake();
    let writes = writes_of(&f);
    let (core, rx) = ready_on(Store::open_in_memory().unwrap(), f, "C1", 2);
    let add = |name: &str| Command::AddReaction("C1".into(), HELLO.into(), name.into());
    core.send(add("+1"));
    wait_for(&core, &rx, |v| v.messages[0].reactions[0].count == 2);
    core.send(add("thumbsup"));
    core.send(add("tada"));
    let v = wait_for(&core, &rx, |v| v.messages[0].reactions.len() == 2);
    assert!(v.messages[0].reactions[0].mine);
    wait_for(&core, &rx, |_| writes.lock().unwrap().len() == 2);
    let mut calls = writes.lock().unwrap().clone();
    calls.sort();
    assert_eq!(
        calls,
        [
            format!("react C1 {HELLO} +1"),
            format!("react C1 {HELLO} tada")
        ]
    );
}

/// Add, then take back at once: the second call waits for the first, so Slack ends without it.
#[test]
fn a_reaction_added_and_taken_back_is_sent_in_that_order() {
    let gate = Arc::new(Semaphore::new(0));
    let mut f = writes_fake();
    f.write_gate = Some(gate.clone());
    let writes = writes_of(&f);
    let (core, rx) = ready_on(Store::open_in_memory().unwrap(), f, "C1", 2);
    let toggle = |count: usize| {
        core.send(Command::ToggleReaction {
            channel: "C1".into(),
            ts: HELLO.into(),
            name: "tada".into(),
        });
        wait_for(&core, &rx, |v| v.messages[0].reactions.len() == count);
    };
    toggle(2);
    // Sent before it is taken back: an add not sent yet is dropped, with no call.
    wait_for(&core, &rx, |_| !writes.lock().unwrap().is_empty());
    toggle(1);
    assert_eq!(
        *writes.lock().unwrap(),
        [format!("react C1 {HELLO} tada")],
        "one call at a time"
    );
    gate.add_permits(2);
    wait_for(&core, &rx, |_| writes.lock().unwrap().len() == 2);
    assert_eq!(
        writes.lock().unwrap()[1],
        format!("unreact C1 {HELLO} tada")
    );
    assert_eq!(core.view().messages[0].reactions.len(), 1);
}
