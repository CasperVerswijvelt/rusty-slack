//! Messages sent and not confirmed outlive what is typed next, and a restart.

use crate::sync_support::*;
use slack_core::*;
use slack_store::{OutboxRecord, Store};
use std::path::Path;
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::Semaphore;

fn save_draft(key: &str, text: &str) -> Command {
    Command::SaveDraft {
        key: key.into(),
        text: text.into(),
    }
}

fn reply(text: &str) -> Command {
    Command::Send {
        channel: "C1".into(),
        thread_ts: Some(HELLO.into()),
        text: text.into(),
        broadcast: false,
    }
}

fn stored_drafts(path: &Path) -> Vec<(String, String)> {
    let drafts = Store::open(path).unwrap().drafts_timed().unwrap();
    drafts.into_iter().map(|d| (d.0, d.1)).collect()
}

/// A core on the cache at `path`, with `n` rows in #general, whose posts
/// fail unless `posts`.
fn restart(path: &Path, posts: bool, n: usize) -> (Core, Receiver<()>) {
    let f = writes_fake();
    if !posts {
        f.write_errors.lock().unwrap().insert("post");
    }
    ready_on(Store::open(path).unwrap(), f, "C1", n)
}

fn outbox(path: &Path) -> Vec<String> {
    let rows = Store::open(path).unwrap().outbox().unwrap();
    rows.into_iter().map(|(_, m)| m.text).collect()
}

fn failed(v: &ViewState) -> bool {
    last_row(v).send_state == SendState::Failed
}

#[test]
fn a_failed_message_survives_typing_on_and_a_restart() {
    let (_tmp, store, path) = file_store();
    drop(store);
    let (core, rx) = restart(&path, false, 2);
    core.send(save_draft("C1", "first"));
    core.send(send("C1", "first"));
    wait_for(&core, &rx, failed);
    core.send(save_draft("C1", "second"));
    core.flush_drafts();
    drop(core);

    let (core, rx) = restart(&path, true, 3);
    let v = wait_for(&core, &rx, failed);
    assert_eq!(texts(&v).last().unwrap(), "first");
    assert_eq!(v.drafts.get("C1").map(String::as_str), Some("second"));
}

/// Signing in again to the workspace finds what was typed and what was not sent.
#[test]
fn an_ended_session_keeps_the_text_and_the_unsent_message() {
    let (_tmp, dir) = scratch();
    let path = dir.join("cache-T1.sqlite");
    let (core, rx) = restart(&path, false, 2);
    core.send(send("C1", "not sent"));
    wait_for(&core, &rx, failed);
    drop(core);

    let store = Store::open(&path).unwrap();
    let f = fake(AuthResult::Revoked);
    let (core, rx) = start(store, f);
    let ended = Status::SignedOut { by_user: false };
    wait_for(&core, &rx, |v| v.status == ended);
    core.send(save_draft("C1", "typed after it ended"));
    core.flush_drafts();
    drop(core);

    let (core, rx) = restart(&path, true, 3);
    let v = wait_for(&core, &rx, failed);
    assert_eq!(texts(&v).last().unwrap(), "not sent");
    let draft = v.drafts.get("C1").map(String::as_str);
    assert_eq!(draft, Some("typed after it ended"));
    let local_id = last_row(&v).local_id.unwrap();
    core.send(Command::RetrySend { local_id });
    wait_for(&core, &rx, |v| last_row(v).send_state == SendState::Sent);
}

#[test]
fn a_failed_reply_survives_typing_on_and_a_restart() {
    let (_tmp, store, path) = file_store();
    drop(store);
    let thread = composer_key("C1", Some(HELLO));
    let open_thread = Command::OpenThread {
        channel: "C1".into(),
        ts: HELLO.into(),
    };
    let shown = |v: &ViewState| {
        let last = v.thread.as_ref().and_then(|t| t.rows.last());
        last.is_some_and(|m| m.send_state == SendState::Failed)
    };
    let (core, rx) = restart(&path, false, 2);
    core.send(open_thread.clone());
    core.send(save_draft(&thread, "first"));
    core.send(reply("first"));
    wait_for(&core, &rx, shown);
    core.send(save_draft(&thread, "second"));
    core.flush_drafts();
    drop(core);

    let (core, rx) = restart(&path, true, 2);
    core.send(open_thread);
    let v = wait_for(&core, &rx, shown);
    assert_eq!(v.drafts.get(&thread).map(String::as_str), Some("second"));
    assert_eq!(outbox(&path), ["first"]);
}

#[test]
fn a_message_in_flight_at_quit_is_a_failed_row_after_a_restart() {
    let (_tmp, store, path) = file_store();
    let mut f = writes_fake();
    f.write_gate = Some(Arc::new(Semaphore::new(0)));
    let (core, rx) = ready_on(store, f, "C1", 2);
    core.send(save_draft("C1", "first"));
    core.send(send("C1", "first"));
    wait_for(&core, &rx, |v| last_row(v).send_state == SendState::Pending);
    core.send(save_draft("C1", "second"));
    core.flush_drafts();
    drop(core);

    let (core, rx) = restart(&path, true, 3);
    let v = wait_for(&core, &rx, failed);
    assert_eq!(texts(&v).last().unwrap(), "first");
    assert_eq!(v.drafts.get("C1").map(String::as_str), Some("second"));
}

#[test]
fn a_retry_after_a_restart_posts_once_and_clears_the_row() {
    let (_tmp, store, path) = file_store();
    drop(store);
    let (core, rx) = restart(&path, false, 2);
    core.send(send("C1", "same"));
    core.send(send("C1", "same"));
    wait_for(&core, &rx, |v| v.messages.len() == 4 && failed(v));
    drop(core);

    // Two with one text: a retry of the second leaves the first.
    let f = writes_fake();
    let writes = writes_of(&f);
    let (core, rx) = ready_on(Store::open(&path).unwrap(), f, "C1", 4);
    let local_id = last_row(&core.view()).local_id.unwrap();
    core.send(Command::RetrySend { local_id });
    wait_for(&core, &rx, |v| {
        v.messages.iter().filter(|m| m.local_id.is_some()).count() == 1
    });
    core.flush_drafts();
    assert_eq!(writes.lock().unwrap().len(), 1);
    assert_eq!(outbox(&path), ["same"]);

    // Deleted, it stays deleted. A new message does not take its id.
    core.send(send("C1", "new"));
    let v = wait_for(&core, &rx, |v| {
        outbox(&path) == ["same"] && texts(v).contains(&"new".into())
    });
    let old = v
        .messages
        .iter()
        .find(|m| m.send_state == SendState::Failed);
    core.send(Command::DiscardFailed {
        local_id: old.unwrap().local_id.unwrap(),
    });
    wait_for(&core, &rx, |v| {
        v.messages.iter().all(|m| m.local_id.is_none())
    });
    core.flush_drafts();
    assert!(outbox(&path).is_empty());
}

#[test]
fn a_message_the_outbox_cannot_take_keeps_its_draft() {
    let (_tmp, store, path) = file_store();
    let block = rusqlite::Connection::open(&path).unwrap();
    block
        .execute_batch(
            "CREATE TRIGGER block BEFORE INSERT ON outbox
             BEGIN SELECT RAISE(ABORT, 'blocked'); END;",
        )
        .unwrap();
    let f = writes_fake();
    f.write_errors.lock().unwrap().insert("post");
    let (core, rx) = ready_on(store, f, "C1", 2);
    core.send(save_draft("C1", "first"));
    core.send(send("C1", "first"));
    wait_for(&core, &rx, failed);
    core.flush_drafts();
    assert_eq!(stored_drafts(&path), [("C1".into(), "first".into())]);
}

/// The core never took the message off its queue: quit writes it with what was typed since.
#[test]
fn a_message_queued_for_a_busy_core_at_quit_is_in_the_draft() {
    let (_tmp, store, path) = file_store();
    let mut f = writes_fake();
    let (entered, blocking) = channel();
    f.write_block = Some(("react", Duration::from_secs(4), entered));
    f.write_errors.lock().unwrap().insert("post");
    let (core, rx) = ready_on(store, f, "C1", 2);
    core.send(Command::ToggleReaction {
        channel: "C1".into(),
        ts: HELLO.into(),
        name: "tada".into(),
    });
    blocking.recv_timeout(Duration::from_secs(5)).unwrap();
    core.send(save_draft("C1", "first"));
    core.send(send("C1", "first"));
    core.send(save_draft("C1", "second"));
    core.flush_drafts();
    let both = Doc::from_draft("first\n\nsecond").to_draft();
    assert_eq!(stored_drafts(&path), [("C1".into(), both)]);
    // The core gets to it after all: each in its place.
    wait_for(&core, &rx, failed);
    core.flush_drafts();
    assert_eq!(stored_drafts(&path), [("C1".into(), "second".into())]);
    assert_eq!(outbox(&path), ["first"]);
}

/// Nothing opens its conversation, so no failed row would show it.
#[test]
fn a_message_of_an_unknown_conversation_joins_the_drafts() {
    let (_tmp, store, path) = file_store();
    let (core, rx) = ready_on(store, writes_fake(), "C1", 2);
    core.flush_drafts();
    drop((core, rx));
    let store = Store::open(&path).unwrap();
    store.save_draft("C404", "typed", 1).unwrap();
    store.put_outbox(&unsent("C404", "a &lt; b")).unwrap();
    let (core, _rx) = start(store, writes_fake());
    let both = Doc::from_draft("typed\n\na < b").to_draft();
    assert_eq!(core.view().drafts.get("C404"), Some(&both));
    assert!(outbox(&path).is_empty());
}

/// No box holds its GIF after a restart, so it stays a failed row, which the Drafts list shows.
#[test]
fn a_message_with_a_gif_of_an_unknown_conversation_keeps_both() {
    let (_tmp, store, path) = file_store();
    let (core, rx) = ready_on(store, writes_fake(), "C1", 2);
    core.flush_drafts();
    drop((core, rx));
    let store = Store::open(&path).unwrap();
    let gif = r#"{"url":"https://media0.giphy.example/1/200w.webp","alt":"gif","width":200,"height":150,"bytes":1000}"#;
    let rich = format!(r#"{{"blocks":[],"gifs":[{gif}],"client_msg_id":"m1"}}"#);
    let message = OutboxRecord {
        rich: Some(rich),
        ..unsent("C404", "look at this")
    };
    store.put_outbox(&message).unwrap();
    let (core, rx) = start(store, writes_fake());
    wait_for(&core, &rx, |v| v.status == Status::Ready);
    core.send(Command::OpenView(ViewKind::Drafts(DraftsTab::Drafts)));
    let v = wait_for(&core, &rx, |v| {
        v.view.as_ref().is_some_and(|d| !d.drafts().is_empty())
    });
    let row = &v.view.as_ref().unwrap().drafts()[0];
    assert_eq!(row.title, "Unknown conversation");
    assert_eq!((row.gifs, row.channel.as_deref()), (1, None));
    assert_eq!(row.full.as_deref(), Some("look at this"));
    assert_eq!(outbox(&path), ["look at this"]);
    core.send(Command::DiscardFailed {
        local_id: row.failed.expect("a failed message"),
    });
    wait_for(&core, &rx, |v| {
        v.view.as_ref().is_some_and(|d| d.drafts().is_empty())
    });
    assert!(outbox(&path).is_empty());
}

/// The files cannot come back, so the text is a draft again, never a row to send without them.
#[test]
fn the_text_of_a_send_with_files_joins_the_draft_after_a_restart() {
    let (_tmp, store, path) = file_store();
    let message = |channel: &str| OutboxRecord {
        files: true,
        ..unsent(channel, "with a file")
    };
    store.save_draft("C1", "typed on", 1).unwrap();
    store.put_outbox(&message("C1")).unwrap();
    store.put_outbox(&message("C2")).unwrap();
    let (core, _rx) = start(store, writes_fake());
    let v = core.view();
    let both = Doc::from_draft("typed on\n\nwith a file").to_draft();
    assert_eq!(v.drafts.get("C1"), Some(&both));
    let alone = Doc::from_draft("with a file").to_draft();
    assert_eq!(v.drafts.get("C2"), Some(&alone));
    assert!(outbox(&path).is_empty());
}

fn unsent(channel: &str, text: &str) -> OutboxRecord {
    OutboxRecord {
        channel: channel.into(),
        thread_ts: None,
        user: Some("U0".into()),
        ts: "1700000300.000100".into(),
        text: text.into(),
        broadcast: false,
        files: false,
        rich: None,
    }
}

#[test]
fn a_message_sent_without_a_session_goes_back_and_sign_out_clears_all() {
    let (_tmp, dir) = scratch();
    let path = dir.join("cache-T1.sqlite");
    Store::open(&path)
        .unwrap()
        .put_outbox(&unsent("C1", "old"))
        .unwrap();
    let sessions = ScriptedSessions {
        teams: vec!["T1".into()],
        loads: Mutex::new(vec![Err(slack_auth::Error::Keychain("denied".into()))]),
        gate: None,
        calls: Arc::default(),
        deleted: Arc::default(),
    };
    let (core, rx) = super::drafts::launch_team(&dir, sessions);
    wait_for(&core, &rx, |v| matches!(v.status, Status::Error(_)));
    core.send(save_draft("C1", "first"));
    core.send(send("C1", "first"));
    core.send(Command::KeepEdit {
        channel: "C1".into(),
        ts: HELLO.into(),
        in_thread: false,
        doc: Some(Doc::from_draft("changed")),
    });
    let v = wait_for(&core, &rx, |v| !v.composer_restores.is_empty());
    assert_eq!(v.composer_restores[0].text, "first");
    assert_eq!(stored_drafts(&path), [("C1".into(), "first".into())]);
    assert_eq!(outbox(&path), ["old"]);
    core.flush_drafts();
    assert_eq!(Store::open(&path).unwrap().edits().unwrap().len(), 1);
    core.send(Command::SignOut);
    wait_for(&core, &rx, |v| {
        v.status == Status::SignedOut { by_user: true }
    });
    assert!(
        !path.exists(),
        "the outbox and unsaved edits go with the cache file"
    );
    drop(core);
}
