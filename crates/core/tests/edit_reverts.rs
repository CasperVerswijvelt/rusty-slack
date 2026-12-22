//! Edits in flight (#93): a refusal puts back what Slack last confirmed, never the text of
//! another edit it did not take. Shared fake source, paused tokio time. No network.

mod pins_support;

use pins_support::*;
use slack_api::{Event, Message};
use slack_core::*;
use slack_store::Store;
use std::path::{Path, PathBuf};
use tokio::sync::oneshot::{Sender, channel};

fn own(text: &str) -> Message {
    Message {
        ts: T4.into(),
        user: Some(ME.into()),
        text: text.into(),
        ..Default::default()
    }
}

/// C1 open with T4 yours, saying "before".
async fn opened() -> Run {
    let s = Shared::plain();
    s.history.lock().unwrap()[3] = own("before");
    let r = start(s).await;
    r.open("C1").await;
    r
}

fn text(v: &ViewState) -> Option<String> {
    let row = v.messages.iter().find(|m| m.ts == T4)?;
    row.edit_text.clone()
}

/// Sends an edit to `new`; answer it through the returned sender.
async fn edit(r: &Run, new: &str) -> Sender<bool> {
    let (tx, rx) = channel();
    r.s.update_gates.lock().unwrap().push_back(rx);
    r.send(Command::EditDoc {
        conversation: "C1".into(),
        ts: T4.into(),
        doc: Doc::from_mrkdwn(new),
    });
    r.settle().await;
    tx
}

async fn answer(r: &Run, edit: Sender<bool>, taken: bool) -> Option<String> {
    edit.send(taken).unwrap();
    r.settle().await;
    text(&r.core.view())
}

fn said(s: &str) -> Option<String> {
    Some(s.into())
}

#[tokio::test(start_paused = true)]
async fn both_refused_in_order() {
    let r = opened().await;
    let one = edit(&r, "one").await;
    let two = edit(&r, "two").await;
    assert_eq!(answer(&r, one, false).await, said("two"));
    assert_eq!(answer(&r, two, false).await, said("before"));
}

#[tokio::test(start_paused = true)]
async fn both_refused_out_of_order() {
    let r = opened().await;
    let one = edit(&r, "one").await;
    let two = edit(&r, "two").await;
    // The first is still on its way.
    assert_eq!(answer(&r, two, false).await, said("one"));
    assert_eq!(answer(&r, one, false).await, said("before"));
}

#[tokio::test(start_paused = true)]
async fn first_taken_second_refused() {
    let r = opened().await;
    let one = edit(&r, "one").await;
    let two = edit(&r, "two").await;
    assert_eq!(answer(&r, one, true).await, said("two"));
    assert_eq!(answer(&r, two, false).await, said("one"));
}

#[tokio::test(start_paused = true)]
async fn first_refused_second_taken() {
    let r = opened().await;
    let one = edit(&r, "one").await;
    let two = edit(&r, "two").await;
    assert_eq!(answer(&r, one, false).await, said("two"));
    assert_eq!(answer(&r, two, true).await, said("two"));
}

#[tokio::test(start_paused = true)]
async fn the_later_answer_of_an_earlier_edit_changes_nothing() {
    let r = opened().await;
    let one = edit(&r, "one").await;
    let two = edit(&r, "two").await;
    assert_eq!(answer(&r, two, true).await, said("two"));
    assert_eq!(answer(&r, one, true).await, said("two"));
}

/// What Slack sends between two saves is what a refusal goes back to.
#[tokio::test(start_paused = true)]
async fn a_change_from_slack_counts_as_confirmed() {
    let r = opened().await;
    let one = edit(&r, "one").await;
    let two = edit(&r, "two").await;
    r.event(Event::MessageChanged {
        channel: "C1".into(),
        message: own("elsewhere"),
    });
    r.settle().await;
    assert_eq!(answer(&r, one, true).await, said("elsewhere"));
    assert_eq!(answer(&r, two, false).await, said("elsewhere"));
    // Also when it is the echo of the first save, after the second was sent.
    let one = edit(&r, "one").await;
    let two = edit(&r, "two").await;
    r.event(Event::MessageChanged {
        channel: "C1".into(),
        message: own("one"),
    });
    r.settle().await;
    assert_eq!(answer(&r, one, true).await, said("one"));
    assert_eq!(answer(&r, two, false).await, said("one"));
}

/// The cache holds confirmed text only, also while a later save is on its way.
#[tokio::test(start_paused = true)]
async fn the_cache_never_takes_text_slack_did_not() {
    let (r, path) = opened_on_disk("edits").await;
    let one = edit(&r, "one").await;
    let two = edit(&r, "two").await;
    answer(&r, one, true).await;
    assert_eq!(cached(&path), said("one"));
    answer(&r, two, false).await;
    assert_eq!(cached(&path), said("one"));
    let _ = std::fs::remove_file(&path);
}

/// [`opened`] on a cache file, to read what it holds.
async fn opened_on_disk(name: &str) -> (Run, PathBuf) {
    on_disk(name, own("before")).await
}

/// [`opened_on_disk`] with `t4` as your message.
async fn on_disk(name: &str, t4: Message) -> (Run, PathBuf) {
    let file = format!("slack-core-{name}-{}.sqlite", std::process::id());
    let path = std::env::temp_dir().join(file);
    let _ = std::fs::remove_file(&path);
    let s = Shared::plain();
    s.history.lock().unwrap()[3] = t4;
    let r = start_with(s, Store::open(&path).unwrap()).await;
    r.open("C1").await;
    (r, path)
}

fn cached(path: &Path) -> Option<String> {
    cached_at(path, T4)
}

fn cached_at(path: &Path, ts: &str) -> Option<String> {
    let store = Store::open(path).unwrap();
    store.message("C1", ts).unwrap().map(|m| m.text)
}

/// A reaction of yours and one from Slack, during an edit: neither caches its text.
#[tokio::test(start_paused = true)]
async fn a_reaction_during_an_edit_keeps_its_text_out_of_the_cache() {
    let (r, path) = opened_on_disk("reactions").await;
    let one = edit(&r, "one").await;
    r.send(Command::ToggleReaction {
        channel: "C1".into(),
        ts: T4.into(),
        name: "eyes".into(),
    });
    r.settle().await;
    assert_eq!(cached(&path), said("before"));
    r.event(Event::ReactionAdded {
        channel: "C1".into(),
        ts: T4.into(),
        name: "tada".into(),
        user: "U1".into(),
    });
    r.settle().await;
    assert_eq!(cached(&path), said("before"));
    assert_eq!(text(&r.core.view()), said("one"));
    answer(&r, one, false).await;
    let _ = std::fs::remove_file(&path);
}

/// Sends a delete; answer it through the returned sender.
async fn delete(r: &Run) -> Sender<bool> {
    let (tx, rx) = channel();
    r.s.delete_gates.lock().unwrap().push_back(rx);
    r.send(Command::Delete {
        channel: "C1".into(),
        ts: T4.into(),
    });
    r.settle().await;
    tx
}

/// A message deleted while its edit is on its way comes back without the refused text,
/// whichever answer comes first.
#[tokio::test(start_paused = true)]
async fn a_refused_delete_does_not_bring_back_a_refused_edit() {
    let r = opened().await;
    let one = edit(&r, "one").await;
    let gone = delete(&r).await;
    answer(&r, one, false).await;
    assert_eq!(answer(&r, gone, false).await, said("before"));
    let two = edit(&r, "two").await;
    let gone = delete(&r).await;
    assert_eq!(answer(&r, gone, false).await, said("two"));
    assert_eq!(answer(&r, two, false).await, said("before"));
}

/// An edit Slack took while the message was deleted is on the row and in the cache.
#[tokio::test(start_paused = true)]
async fn a_refused_delete_brings_back_a_taken_edit() {
    let (r, path) = opened_on_disk("deletes").await;
    let one = edit(&r, "one").await;
    let gone = delete(&r).await;
    answer(&r, one, true).await;
    assert_eq!(answer(&r, gone, false).await, said("one"));
    assert_eq!(cached(&path), said("one"));
    let _ = std::fs::remove_file(&path);
}

#[tokio::test(start_paused = true)]
async fn a_message_is_unconfirmed_while_its_edit_is_on_its_way() {
    let r = opened().await;
    assert!(!r.core.view().edit_unconfirmed("C1", T4));
    let one = edit(&r, "one").await;
    assert!(r.core.view().edit_unconfirmed("C1", T4));
    answer(&r, one, true).await;
    assert!(!r.core.view().edit_unconfirmed("C1", T4));
}

const T5: &str = "1700000500.000000";

// Built a handful of times in one test.
#[allow(clippy::large_enum_variant)]
enum Step {
    Command(Command),
    Event(Event),
}

/// Other writes of the row during an edit: none caches its text.
#[tokio::test(start_paused = true)]
async fn writes_during_an_edit_keep_its_text_out_of_the_cache() {
    let channel = || "C1".to_string();
    let ts = || Some(T4.to_string());
    let pinned = || Event::PinAdded {
        channel: channel(),
        ts: ts(),
        created_by: Some("U1".into()),
    };
    let reply = Message {
        ts: T5.into(),
        thread_ts: ts(),
        user: Some("U1".into()),
        text: "reply".into(),
        ..Default::default()
    };
    // `message_replied` may carry the parent without its text.
    let parent = Message {
        reply_count: 1,
        ..own("")
    };
    let toggle_pin = Command::TogglePin {
        channel: channel(),
        ts: T4.into(),
    };
    let hide = Command::HideUnfurl {
        channel: channel(),
        ts: T4.into(),
        attachment_id: 1,
    };
    let unpinned = Event::PinRemoved {
        channel: channel(),
        ts: ts(),
        has_pins: Some(false),
    };
    let replied = Event::Message {
        channel: channel(),
        message: reply,
    };
    let changed = Event::MessageChanged {
        channel: channel(),
        message: parent,
    };
    let cases = [
        ("pin", vec![Step::Command(toggle_pin)]),
        ("pin-added", vec![Step::Event(pinned())]),
        (
            "pin-removed",
            vec![Step::Event(pinned()), Step::Event(unpinned)],
        ),
        ("hide-preview", vec![Step::Command(hide)]),
        ("new-reply", vec![Step::Event(replied)]),
        ("parent-changed", vec![Step::Event(changed)]),
    ];
    let mut leaked = Vec::new();
    for (name, steps) in cases {
        let preview = slack_api::Attachment {
            id: Some(1),
            from_url: Some("https://example.com/a".into()),
            ..Default::default()
        };
        let t4 = Message {
            attachments: Some(vec![preview]),
            ..own("before")
        };
        let (r, path) = on_disk(name, t4).await;
        let _one = edit(&r, "one").await;
        for step in steps {
            match step {
                Step::Command(c) => r.send(c),
                Step::Event(e) => r.event(e),
            }
            r.settle().await;
        }
        if cached(&path) != said("before") {
            leaked.push(name);
        }
        let _ = std::fs::remove_file(&path);
    }
    assert_eq!(leaked, Vec::<&str>::new());
}

/// A message that arrived during a refetch is stored with the page: without the text of an
/// edit still on its way, in a conversation and in a thread.
#[tokio::test(start_paused = true)]
async fn a_refetch_keeps_the_text_of_an_edit_out_of_the_cache() {
    let thread = Command::OpenThread {
        channel: "C1".into(),
        ts: T4.into(),
    };
    let conversation = Command::OpenChannel("C1".into());
    let cases = [
        ("refetch", conversation, None),
        ("thread-refetch", thread, Some(T4.to_string())),
    ];
    let mut leaked = Vec::new();
    for (name, open, thread_ts) in cases {
        let (r, path) = opened_on_disk(name).await;
        if thread_ts.is_none() {
            r.send(Command::OpenChannel("C2".into()));
            r.settle().await;
        }
        let (release, gate) = channel();
        r.s.history_gates.lock().unwrap().push_back(gate);
        r.send(open);
        r.settle().await;
        let message = Message {
            ts: T5.into(),
            thread_ts,
            ..own("before")
        };
        r.event(Event::Message {
            channel: "C1".into(),
            message,
        });
        r.settle().await;
        let (answer, gate) = channel();
        r.s.update_gates.lock().unwrap().push_back(gate);
        r.send(Command::EditDoc {
            conversation: "C1".into(),
            ts: T5.into(),
            doc: Doc::from_mrkdwn("one"),
        });
        r.settle().await;
        release.send(true).unwrap();
        r.settle().await;
        if cached_at(&path, T5) != said("before") {
            leaked.push(name);
        }
        drop(answer);
        let _ = std::fs::remove_file(&path);
    }
    assert_eq!(leaked, Vec::<&str>::new());
}
