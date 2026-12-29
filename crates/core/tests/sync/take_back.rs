//! Taking back the message just sent: deleted once, its text back once it is gone.

use crate::sync_support::*;
use slack_core::*;
use slack_store::Store;
use std::collections::HashSet;
use std::path::Path;
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex};
use tokio::sync::Semaphore;

struct Run {
    core: Core,
    rx: Receiver<()>,
    writes: Arc<Mutex<Vec<String>>>,
    errors: Arc<Mutex<HashSet<&'static str>>>,
}

/// #general open with its two messages.
fn run(store: Store, f: Fake) -> Run {
    let (writes, errors) = (writes_of(&f), f.write_errors.clone());
    let (core, rx) = ready_on(store, f, "C1", 2);
    Run {
        core,
        rx,
        writes,
        errors,
    }
}

fn plain() -> Run {
    run(cached_store(), writes_fake())
}

fn take_back(key: &str) -> Command {
    Command::TakeBack(key.into())
}

fn sent(v: &ViewState, n: usize) -> bool {
    v.messages.len() == n && last_row(v).local_id.is_none()
}

fn back(v: &ViewState) -> Vec<(String, String)> {
    let of = |r: &ComposerRestore| (r.key.clone(), r.text.clone());
    v.composer_restores.iter().map(of).collect()
}

impl Run {
    fn until(&self, f: impl Fn(&ViewState) -> bool) -> Arc<ViewState> {
        wait_for(&self.core, &self.rx, f)
    }

    fn send_posted(&self, text: &str, rows: usize) {
        self.core.send(send("C1", text));
        self.until(|v| sent(v, rows));
    }

    fn deletes(&self) -> Vec<String> {
        let writes = self.writes.lock().unwrap();
        let deletes = writes.iter().filter(|w| w.starts_with("delete"));
        deletes.cloned().collect()
    }

    /// Every command so far ran, and nothing was deleted or given back.
    fn nothing(&self) {
        settle(&self.core, &self.rx);
        assert_eq!(self.deletes(), [""; 0]);
        assert_eq!(back(&self.core.view()), []);
    }
}

fn stored(path: &Path) -> (Vec<String>, Vec<String>) {
    let store = Store::open(path).unwrap();
    let outbox = store.outbox().unwrap().into_iter().map(|(_, m)| m.text);
    let drafts = store.drafts_timed().unwrap().into_iter().map(|d| d.1);
    (drafts.collect(), outbox.collect())
}

#[test]
fn takes_back_in_a_channel_once() {
    let (_tmp, store, path) = file_store();
    let r = run(store, writes_fake());
    r.send_posted("one", 3);
    r.send_posted("two", 4);
    for _ in 0..2 {
        r.core.send(take_back("C1"));
    }
    let v = r.until(|v| v.taken_back == 1);
    assert_eq!(texts(&v), ["hello", "mine", "one"]);
    assert_eq!(back(&v), [("C1".into(), "two".into())]);
    // Kept at once: the app may never save the box.
    r.core.flush_drafts();
    let draft = Doc::from_draft("two").to_draft();
    assert_eq!(stored(&path), (vec![draft], vec![]));
    r.core.send(take_back("C1"));
    settle(&r.core, &r.rx);
    let ts = posted_ts(1);
    assert_eq!(
        r.deletes(),
        [format!("delete C1 {ts}")],
        "not the one before"
    );
}

#[test]
fn takes_back_in_a_thread() {
    let mut f = writes_fake();
    f.threads
        .insert(HELLO.into(), vec![thread_page(HELLO, &[], None)]);
    let r = run(cached_store(), f);
    r.core.send(Command::OpenThread {
        channel: "C1".into(),
        ts: HELLO.into(),
    });
    let replies = |v: &ViewState| v.thread.as_ref().map_or(0, |t| t.rows.len());
    r.until(|v| replies(v) == 1);
    r.core.send(Command::Send {
        channel: "C1".into(),
        thread_ts: Some(HELLO.into()),
        text: "a reply".into(),
        broadcast: true,
    });
    r.until(|v| replies(v) == 2 && sent(v, 3));
    let key = composer_key("C1", Some(HELLO));
    r.core.send(take_back("C1"));
    r.core.send(take_back(&key));
    let v = r.until(|v| v.taken_back == 1);
    assert_eq!((replies(&v), v.messages.len()), (1, 2), "gone from both");
    assert_eq!(back(&v), [(key, "a reply".into())]);
    assert_eq!(r.deletes(), [format!("delete C1 {}", posted_ts(0))]);
}

#[test]
fn a_press_while_it_is_sending_deletes_it_once_after_the_answer() {
    let mut f = writes_fake();
    let gate = Arc::new(Semaphore::new(0));
    f.write_gate = Some(gate.clone());
    let r = run(cached_store(), f);
    r.core.send(send("C1", "early"));
    r.until(|v| v.messages.len() == 3);
    r.core.send(take_back("C1"));
    r.core.send(take_back("C1"));
    // Leaving does not end what was asked.
    r.nothing();
    gate.add_permits(2);
    let v = r.until(|v| v.taken_back == 1);
    assert_eq!(back(&v), [("C1".into(), "early".into())]);
    assert_eq!(r.deletes(), [format!("delete C1 {}", posted_ts(0))]);
}

#[test]
fn a_failed_post_stays_a_failed_message() {
    let mut f = writes_fake();
    let gate = Arc::new(Semaphore::new(0));
    f.write_gate = Some(gate.clone());
    f.write_errors.lock().unwrap().insert("post");
    let r = run(cached_store(), f);
    r.core.send(send("C1", "early"));
    r.until(|v| v.messages.len() == 3);
    r.core.send(take_back("C1"));
    gate.add_permits(9);
    let v = r.until(|v| last_row(v).send_state == SendState::Failed);
    // Sent after all by hand: not taken back either.
    r.errors.lock().unwrap().clear();
    r.core.send(Command::RetrySend {
        local_id: last_row(&v).local_id.unwrap(),
    });
    r.until(|v| sent(v, 3));
    r.core.send(take_back("C1"));
    r.nothing();
}

#[test]
fn a_refused_delete_leaves_the_message_and_gives_no_text() {
    let (_tmp, store, path) = file_store();
    let r = run(store, writes_fake());
    r.send_posted("stays", 3);
    r.errors.lock().unwrap().insert("delete");
    r.core.send(take_back("C1"));
    let v = r.until(|v| v.toast.is_some() && v.messages.len() == 3);
    assert_eq!(texts(&v)[2], "stays");
    settle(&r.core, &r.rx);
    let v = r.core.view();
    assert_eq!((back(&v), v.taken_back), (vec![], 0));
    r.core.flush_drafts();
    assert_eq!(stored(&path), (vec![], vec![]));
}

/// The text is on disk before the delete goes out.
#[test]
fn a_quit_before_the_answer_keeps_the_text() {
    let (_tmp, store, path) = file_store();
    let mut f = writes_fake();
    let gate = Arc::new(Semaphore::new(1));
    f.write_gate = Some(gate.clone());
    let r = run(store, f);
    r.send_posted("keep me", 3);
    r.core.send(Command::SaveDraft {
        key: "C1".into(),
        text: "typed on".into(),
    });
    r.core.send(take_back("C1"));
    r.until(|v| v.messages.len() == 2);
    r.core.flush_drafts();
    drop(r);
    let (core, _rx) = start(Store::open(&path).unwrap(), writes_fake());
    let both = Doc::from_draft("typed on\n\nkeep me").to_draft();
    assert_eq!(core.view().drafts.get("C1"), Some(&both));
}

#[test]
fn leaving_the_conversation_ends_it() {
    let left: [&[Command]; 3] = [
        &[
            Command::OpenChannel("C2".into()),
            Command::OpenChannel("C1".into()),
        ],
        &[Command::OpenView(ViewKind::Unreads)],
        // What a switch of workspace says.
        &[Command::ConversationSeen(None)],
    ];
    for away in left {
        let r = plain();
        r.send_posted("old", 3);
        r.core.send(Command::ConversationSeen(Some("C1".into())));
        for cmd in away {
            r.core.send(cmd.clone());
            if let Command::OpenChannel(id) = cmd {
                r.until(|v| v.selected.as_ref() == Some(id));
            }
        }
        r.core.send(take_back("C1"));
        r.nothing();
    }
}

#[test]
fn another_window_in_front_does_not_end_it() {
    let r = plain();
    r.send_posted("still here", 3);
    r.core.send(Command::ConversationSeen(Some("C1".into())));
    r.core.send(Command::WindowFocus(None));
    r.core.send(Command::ConversationSeen(None));
    r.core.send(Command::WindowFocus(Some(Win::Main)));
    r.core.send(Command::ConversationSeen(Some("C1".into())));
    r.core.send(take_back("C1"));
    r.until(|v| v.taken_back == 1);
}

/// Only the last thing done with this box, and only a plain message.
#[test]
fn an_edit_or_another_kind_of_send_ends_it() {
    let doc = || Doc::from_draft("/remind me");
    let others = [
        Command::Edit {
            channel: "C1".into(),
            ts: posted_ts(0),
            text: "changed".into(),
        },
        Command::RunSlash {
            conversation: "C1".into(),
            thread: None,
            doc: doc(),
        },
        Command::Scheduled(ScheduledCommand::ScheduleDoc {
            conversation: "C1".into(),
            thread: None,
            doc: doc(),
            post_at: 4_000_000_000,
        }),
    ];
    for other in others {
        let r = plain();
        r.send_posted("plain", 3);
        r.core.send(other);
        r.core.send(take_back("C1"));
        settle(&r.core, &r.rx);
        assert_eq!(r.deletes(), [""; 0]);
    }
}

/// "maybe" sent, and its delete asked for with these errors; waits until it shows again.
fn asked_with(errors: &[&'static str], store: Store) -> Run {
    let r = run(store, writes_fake());
    r.send_posted("maybe", 3);
    r.errors.lock().unwrap().extend(errors);
    r.core.send(take_back("C1"));
    r.until(|v| {
        let said = |t: &slack_core::Toast| t.text.starts_with("Couldn't delete the message.");
        v.toast.as_ref().is_some_and(said) || matches!(v.status, Status::Offline)
    });
    r
}

#[test]
fn a_lost_answer_keeps_the_text_on_disk_until_it_is_known() {
    let (_tmp, store, path) = file_store();
    let r = asked_with(&["delete lost", "look"], store);
    settle(&r.core, &r.rx);
    assert_eq!(back(&r.core.view()), []);
    r.core.flush_drafts();
    assert_eq!(stored(&path), (vec![], vec!["maybe".into()]));
    drop(r);
    let (core, _rx) = start(Store::open(&path).unwrap(), writes_fake());
    let draft = Doc::from_draft("maybe").to_draft();
    assert_eq!(core.view().drafts.get("C1"), Some(&draft));
}

#[test]
fn a_lost_answer_for_a_message_that_is_gone_gives_the_text_back() {
    let (_tmp, store, path) = file_store();
    let r = asked_with(&["delete lost", "look gone"], store);
    let v = r.until(|v| v.taken_back == 1);
    assert_eq!(back(&v), [("C1".into(), "maybe".into())]);
    let v = r.until(|v| v.messages.len() == 2);
    assert_eq!(texts(&v), ["hello", "mine"]);
    let draft = Doc::from_draft("maybe").to_draft();
    r.until(|_| stored(&path) == (vec![draft.clone()], vec![]));
}

#[test]
fn a_lost_answer_for_a_message_still_there_drops_the_copy() {
    let (_tmp, store, path) = file_store();
    let r = asked_with(&["delete lost"], store);
    r.until(|_| stored(&path) == (vec![], vec![]));
    let v = r.core.view();
    assert_eq!((back(&v), v.messages.len()), (vec![], 3));
}

/// It never reached Slack: refused, not lost.
#[test]
fn a_press_while_offline_leaves_the_message_and_no_copy() {
    let (_tmp, store, path) = file_store();
    let r = asked_with(&["delete offline", "look"], store);
    assert_eq!(r.core.view().messages.len(), 3);
    settle(&r.core, &r.rx);
    r.core.flush_drafts();
    assert_eq!(stored(&path), (vec![], vec![]));
    assert_eq!(back(&r.core.view()), []);
}
