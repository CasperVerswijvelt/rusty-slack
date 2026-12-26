//! Drafts and recents.

use crate::sync_support::*;
use slack_core::*;
use slack_store::Store;
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::Semaphore;

// Drafts and recents (T5a).

fn stored_drafts(path: &std::path::Path) -> Vec<(String, String)> {
    let drafts = Store::open(path).unwrap().drafts_timed().unwrap();
    drafts.into_iter().map(|d| (d.0, d.1)).collect()
}

fn save_draft(key: &str, text: &str) -> Command {
    Command::SaveDraft {
        key: key.into(),
        text: text.into(),
    }
}

fn pair(a: &str, b: &str) -> (String, String) {
    (a.into(), b.into())
}

#[test]
fn drafts_load_on_start() {
    let store = cached_store();
    // Stored keys are the on-disk format: `composer_key` must keep finding them.
    store.save_draft("C1", "channel words", 1).unwrap();
    store
        .save_draft(&format!("C1:{HELLO}"), "thread words", 2)
        .unwrap();
    let thread = composer_key("C1", Some(HELLO));
    let (core, _rx) = start(store, fake(AuthResult::Ok));
    let v = core.view();
    assert_eq!(
        v.drafts.get("C1").map(String::as_str),
        Some("channel words")
    );
    assert_eq!(
        v.drafts.get(&thread).map(String::as_str),
        Some("thread words")
    );
    let c1 = v.sections[0].rows.iter().find(|r| r.id == "C1").unwrap();
    assert!(c1.has_draft);
}

#[test]
fn thread_draft_gives_no_row_marker() {
    let store = cached_store();
    store
        .save_draft(&composer_key("C1", Some(HELLO)), "reply", 1)
        .unwrap();
    let (core, _rx) = start(store, fake(AuthResult::Ok));
    assert!(core.view().sections[0].rows.iter().all(|r| !r.has_draft));
}

#[test]
fn flush_drafts_writes_pending() {
    let (_tmp, store, path) = file_store();
    let (core, rx) = start(store, fake(AuthResult::Ok));
    wait_for(&core, &rx, |v| v.status == Status::Ready);
    core.send(save_draft("C1", "not yet written"));
    core.flush_drafts();
    assert_eq!(stored_drafts(&path), [pair("C1", "not yet written")]);
    let v = wait_for(&core, &rx, |v| v.drafts.contains_key("C1"));
    assert!(
        v.sections[0]
            .rows
            .iter()
            .any(|r| r.id == "C1" && r.has_draft)
    );
}

#[test]
fn draft_empty_text_deletes() {
    let (_tmp, store, path) = file_store();
    store.save_draft("C2", "keep", 1).unwrap();
    let (core, rx) = start(store, fake(AuthResult::Ok));
    // The first sync done: a flush then never waits on it past its 1 s bound (it did once on
    // the Windows CI runner).
    wait_for(&core, &rx, |v| v.status == Status::Ready);
    core.send(save_draft("C1", "words"));
    core.flush_drafts();
    assert_eq!(
        stored_drafts(&path),
        [pair("C1", "words"), pair("C2", "keep")]
    );
    core.send(save_draft("C1", " \n\t "));
    core.flush_drafts();
    assert_eq!(stored_drafts(&path), [pair("C2", "keep")]);
    let v = wait_for(&core, &rx, |v| !v.drafts.contains_key("C1"));
    assert_eq!(v.drafts.len(), 1);
}

#[tokio::test(start_paused = true)]
async fn draft_save_debounced() {
    let (_tmp, store, path) = file_store();
    let core = Core::start_in_runtime(
        store,
        fake(AuthResult::Ok),
        chrono_tz::UTC,
        MediaOptions::default(),
        || {},
    );
    let ms = |n| tokio::time::sleep(Duration::from_millis(n));
    core.send(save_draft("C1", "a"));
    ms(300).await;
    core.send(save_draft("C1", "ab"));
    ms(300).await;
    assert!(
        stored_drafts(&path).is_empty(),
        "each edit restarts the wait"
    );
    ms(150).await;
    assert_eq!(stored_drafts(&path), [pair("C1", "ab")]);
    assert_eq!(core.view().drafts.get("C1").map(String::as_str), Some("ab"));
}

#[test]
fn draft_deleted_after_send() {
    let (_tmp, store, path) = file_store();
    let thread = composer_key("C1", Some(HELLO));
    store.save_draft("C1", "mine too", 1).unwrap();
    store.save_draft(&thread, "reply", 1).unwrap();
    store.save_draft("C2", "other", 1).unwrap();
    let f = writes_fake();
    f.write_errors.lock().unwrap().insert("post");
    let errors = f.write_errors.clone();
    let (core, rx) = ready_on(store, f, "C1", 2);

    // The outbox has the text of a failed send, not its draft.
    core.send(send("C1", "mine too"));
    wait_for(&core, &rx, |v| last_row(v).send_state == SendState::Failed);
    core.flush_drafts();
    assert_eq!(stored_drafts(&path).len(), 2);

    errors.lock().unwrap().clear();
    let local_id = last_row(&core.view()).local_id.unwrap();
    core.send(Command::RetrySend { local_id });
    wait_for(&core, &rx, |v| last_row(v).send_state == SendState::Sent);
    core.send(Command::Send {
        channel: "C1".into(),
        thread_ts: Some(HELLO.into()),
        text: "reply".into(),
        broadcast: false,
    });
    let v = wait_for(&core, &rx, |v| v.drafts.len() == 1);
    assert_eq!(v.drafts.get("C2").map(String::as_str), Some("other"));
    assert_eq!(stored_drafts(&path), [pair("C2", "other")]);
}

#[test]
fn draft_typed_while_sending_stays() {
    let gate = Arc::new(Semaphore::new(0));
    let (_tmp, store, path) = file_store();
    let mut f = writes_fake();
    f.write_gate = Some(gate.clone());
    let (core, rx) = ready_on(store, f, "C1", 2);
    core.send(send("C1", "first"));
    core.send(save_draft("C1", "second"));
    core.flush_drafts();
    gate.add_permits(1);
    wait_for(&core, &rx, |v| last_row(v).send_state == SendState::Sent);
    core.flush_drafts();
    assert_eq!(stored_drafts(&path), [pair("C1", "second")]);
}

#[test]
fn recents_ordered_by_open() {
    let (_tmp, store, path) = file_store();
    let (core, rx) = start(store, fake(AuthResult::Ok));
    wait_for(&core, &rx, |v| v.status == Status::Ready);
    for id in ["C1", "C2", "D1", "C1"] {
        core.send(Command::OpenChannel(id.into()));
        wait_for(&core, &rx, |v| v.selected.as_deref() == Some(id));
    }
    let v = wait_for(&core, &rx, |v| v.recents.len() == 3);
    assert_eq!(v.recents, ["C1", "D1", "C2"]);
    assert_eq!(
        Store::open(&path).unwrap().recents().unwrap(),
        ["C1", "D1", "C2"]
    );
    drop(core);
    let (core, _rx) = start(Store::open(&path).unwrap(), fake(AuthResult::Ok));
    assert_eq!(core.view().recents, ["C1", "D1", "C2"], "loaded at start");
}

#[test]
fn retry_keeps_newer_draft() {
    let (_tmp, store, path) = file_store();
    let f = writes_fake();
    f.write_errors.lock().unwrap().insert("post");
    let errors = f.write_errors.clone();
    let (core, rx) = ready_on(store, f, "C1", 2);
    core.send(save_draft("C1", "A"));
    core.send(send("C1", "A"));
    wait_for(&core, &rx, |v| last_row(v).send_state == SendState::Failed);
    core.send(save_draft("C1", "B"));
    core.flush_drafts();
    errors.lock().unwrap().clear();
    let local_id = last_row(&core.view()).local_id.unwrap();
    core.send(Command::RetrySend { local_id });
    let v = wait_for(&core, &rx, |v| last_row(v).send_state == SendState::Sent);
    assert_eq!(v.drafts.get("C1").map(String::as_str), Some("B"));
    core.flush_drafts();
    assert_eq!(stored_drafts(&path), [pair("C1", "B")]);
}

#[test]
fn failed_draft_write_is_retried() {
    let (_tmp, store, path) = file_store();
    // A second connection makes writes of C1's draft fail until the trigger goes.
    let block = rusqlite::Connection::open(&path).unwrap();
    block
        .execute_batch(
            "CREATE TRIGGER block BEFORE INSERT ON drafts WHEN NEW.key = 'C1'
             BEGIN SELECT RAISE(ABORT, 'blocked'); END;",
        )
        .unwrap();
    let (core, rx) = start(store, fake(AuthResult::Ok));
    wait_for(&core, &rx, |v| v.status == Status::Ready);
    core.send(save_draft("C1", "kept"));
    core.send(save_draft("C2", "other"));
    core.flush_drafts();
    assert_eq!(
        stored_drafts(&path),
        [pair("C2", "other")],
        "flush tries every key"
    );
    wait_for(&core, &rx, |v| matches!(v.status, Status::Error(_)));
    block.execute_batch("DROP TRIGGER block;").unwrap();
    core.flush_drafts();
    assert_eq!(
        stored_drafts(&path),
        [pair("C1", "kept"), pair("C2", "other")]
    );
}

// Message edits not saved.

fn keep_edit(ts: &str, doc: Option<Doc>) -> Command {
    Command::KeepEdit {
        channel: "C1".into(),
        ts: ts.into(),
        in_thread: ts == HELLO,
        doc,
    }
}

fn underlined(text: &str) -> Doc {
    let style = Style {
        underline: true,
        ..Style::default()
    };
    let text = text.to_string();
    Doc {
        blocks: vec![DocBlock::Paragraph(vec![Inline::Text { text, style }])],
    }
}

#[test]
fn an_unsaved_edit_is_there_after_a_restart_as_it_was_typed() {
    let (_tmp, store, path) = file_store();
    let restart = |changes: &[(&str, Option<Doc>)]| {
        let store = Store::open(&path).unwrap();
        let (core, _rx) = ready_on(store, writes_fake(), "C1", 2);
        let v = core.view();
        for (ts, doc) in changes {
            core.send(keep_edit(ts, doc.clone()));
        }
        core.flush_drafts();
        assert!(v.drafts.is_empty(), "an edit is no draft");
        let kept = v.kept_edits.iter();
        kept.map(|e| (e.ts.clone(), e.in_thread, e.doc.clone()))
            .collect::<Vec<_>>()
    };
    drop(store);
    let none = restart(&[
        (MINE, Some(Doc::from_draft("half"))),
        // Emptied, and one with what a draft's text cannot say.
        (HELLO, Some(Doc::default())),
        (MINE, Some(underlined("half a thought"))),
    ]);
    assert!(none.is_empty());
    let kept = restart(&[(HELLO, None)]);
    assert_eq!(kept.len(), 2);
    assert!(kept.contains(&(MINE.into(), false, underlined("half a thought"))));
    assert!(kept.contains(&(HELLO.into(), true, Doc::default())));
    assert_eq!(
        restart(&[]),
        [(MINE.into(), false, underlined("half a thought"))]
    );
}

#[test]
fn deleting_the_message_drops_its_unsaved_edit() {
    let (_tmp, store, path) = file_store();
    let (core, rx) = ready_on(store, writes_fake(), "C1", 2);
    core.send(keep_edit(MINE, Some(Doc::from_draft("changed"))));
    core.flush_drafts();
    let edits = || Store::open(&path).unwrap().edits().unwrap().len();
    assert_eq!(edits(), 1);
    core.send(keep_edit(MINE, None));
    core.send(Command::Delete {
        channel: "C1".into(),
        ts: MINE.into(),
    });
    wait_for(&core, &rx, |v| v.messages.len() == 1);
    core.flush_drafts();
    assert_eq!(edits(), 0);
}

// Drafts on quit while the core thread is busy (#19).

/// `launch_team` for "T1" in `dir`.
pub fn launch_team(
    dir: &std::path::Path,
    sessions: impl slack_auth::SessionStore + Send + 'static,
) -> (Core, Receiver<()>) {
    let (tx, rx) = channel();
    let tx = Mutex::new(tx);
    let core = Core::launch_team(
        dir.to_path_buf(),
        "T1".into(),
        sessions,
        chrono_tz::UTC,
        None,
        Default::default(),
        move || {
            let _ = tx.lock().unwrap().send(());
        },
    );
    (core, rx)
}

#[test]
fn flush_before_session_loaded_writes_draft() {
    let (_tmp, dir) = scratch();
    let (release, wait) = channel();
    let sessions = SlowSessions {
        teams: vec!["T1".into()],
        release: Mutex::new(wait),
    };
    let (core, _rx) = launch_team(&dir, sessions);
    core.send(save_draft("C1", "typed during the Keychain prompt"));
    core.flush_drafts();
    assert_eq!(
        stored_drafts(&dir.join("cache-T1.sqlite")),
        [pair("C1", "typed during the Keychain prompt")]
    );
    let _ = release.send(());
    drop(core);
}

#[test]
fn flush_while_core_thread_blocked_writes_draft() {
    let (_tmp, store, path) = file_store();
    let mut f = fake(AuthResult::Ok);
    let (release, gate) = channel();
    f.boot_block = Some(Mutex::new(gate));
    let (entered, booting) = channel();
    f.boot_entered = Some(entered);
    let (core, _rx) = start(store, f);
    booting.recv_timeout(Duration::from_secs(5)).unwrap();
    core.send(save_draft("C1", "typed during a slow first sync"));
    core.flush_drafts();
    assert!(booting.try_recv().is_err(), "quit waited for the thread");
    assert_eq!(
        stored_drafts(&path),
        [pair("C1", "typed during a slow first sync")]
    );
    let _ = release.send(());
    drop(core);
}

#[test]
fn flush_while_core_thread_blocked_skips_posted_draft() {
    let (_tmp, store, path) = file_store();
    let mut f = writes_fake();
    let (entered, blocking) = channel();
    f.write_block = Some(("react", Duration::from_millis(1500), entered));
    let (core, rx) = ready_on(store, f, "C1", 2);
    core.send(save_draft("C1", "hello"));
    // The app clears the composer on send without a `SaveDraft("")`.
    core.send(send("C1", "hello"));
    wait_for(&core, &rx, |v| {
        last_row(v).send_state == SendState::Sent && v.drafts.is_empty()
    });
    core.send(Command::ToggleReaction {
        channel: "C1".into(),
        ts: HELLO.into(),
        name: "tada".into(),
    });
    blocking.recv_timeout(Duration::from_secs(5)).unwrap();
    core.flush_drafts();
    assert_eq!(
        stored_drafts(&path),
        Vec::<(String, String)>::new(),
        "the posted draft is not written back"
    );
    drop(core);
}

#[test]
fn draft_saved_while_keychain_unreadable() {
    let (_tmp, dir) = scratch();
    let sessions = ScriptedSessions {
        teams: vec!["T1".into()],
        loads: Mutex::new(vec![Err(slack_auth::Error::Keychain("denied".into()))]),
        gate: None,
        calls: Arc::default(),
        deleted: Arc::default(),
    };
    let (core, rx) = launch_team(&dir, sessions);
    wait_for(&core, &rx, |v| matches!(v.status, Status::Error(_)));
    core.send(save_draft("C1", "typed on the error screen"));
    // A wait far past the quit's own: a slow disk must not look like no answer.
    assert!(
        core.flush_drafts_within(Duration::from_secs(20)),
        "the core thread answered"
    );
    assert_eq!(
        stored_drafts(&dir.join("cache-T1.sqlite")),
        [pair("C1", "typed on the error screen")]
    );
    drop(core);
}

#[test]
fn flush_does_not_resurrect_sent_draft() {
    let (_tmp, dir) = scratch();
    let cache = Store::open(&dir.join("cache-T1.sqlite")).unwrap();
    cache.save_draft("C1", "old", 1).unwrap();
    cache.save_draft("C2", "keep", 1).unwrap();
    drop(cache);
    let (release, wait) = channel();
    let sessions = SlowSessions {
        teams: vec!["T1".into()],
        release: Mutex::new(wait),
    };
    let (core, _rx) = launch_team(&dir, sessions);
    core.send(save_draft("C1", "new words"));
    core.send(save_draft("C1", ""));
    core.flush_drafts();
    assert_eq!(
        stored_drafts(&dir.join("cache-T1.sqlite")),
        [pair("C2", "keep")],
        "the cleared draft is deleted, not written back"
    );
    let _ = release.send(());
    drop(core);
}
