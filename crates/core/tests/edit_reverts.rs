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
    let file = format!("slack-core-{name}-{}.sqlite", std::process::id());
    let path = std::env::temp_dir().join(file);
    let _ = std::fs::remove_file(&path);
    let s = Shared::plain();
    s.history.lock().unwrap()[3] = own("before");
    let r = start_with(s, Store::open(&path).unwrap()).await;
    r.open("C1").await;
    (r, path)
}

fn cached(path: &Path) -> Option<String> {
    let store = Store::open(path).unwrap();
    let rows = store
        .messages_before("C1", "1800000000.000000", 10)
        .unwrap();
    rows.into_iter().find(|m| m.ts == T4).map(|m| m.text)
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
