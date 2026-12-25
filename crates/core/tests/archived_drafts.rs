//! Drafts of archived channels: the Drafts list keeps their name and text. Fake source, paused
//! tokio time.

mod pins_support;

use pins_support::*;
use slack_api::Event;
use slack_core::*;
use std::sync::atomic::Ordering;

fn save(r: &Run, key: &str, text: &str) {
    r.send(Command::SaveDraft {
        key: key.into(),
        text: text.into(),
    });
}

fn rows(v: &ViewState) -> &[DraftRow] {
    v.view.as_ref().map_or(&[], |d| d.drafts())
}

fn row<'a>(v: &'a ViewState, key: &str) -> Option<&'a DraftRow> {
    rows(v).iter().find(|r| r.key == key)
}

async fn drafts(r: &Run) -> std::sync::Arc<ViewState> {
    r.send(Command::OpenView(ViewKind::Drafts(DraftsTab::Drafts)));
    r.settle().await;
    r.core.view()
}

fn archive(r: &Run) {
    r.event(Event::ChannelArchived {
        channel: "C1".into(),
        archived: true,
    });
}

/// Not open and the channel browser never loaded: the model still knows the name.
#[tokio::test(start_paused = true)]
async fn a_channel_archived_while_not_open_keeps_its_name() {
    let r = start(Shared::plain()).await;
    r.open("D1").await;
    save(&r, "C1", "words");
    save(&r, &composer_key("C1", Some(T1)), "a reply");
    archive(&r);
    r.settle().await;
    let v = drafts(&r).await;
    let top = row(&v, "C1").unwrap();
    assert_eq!(
        (top.title.as_str(), top.channel.as_deref(), top.can_send),
        ("#general", Some("C1"), false)
    );
    assert_eq!(top.full.as_deref(), Some("words"));
    let reply = row(&v, &composer_key("C1", Some(T1))).unwrap();
    assert_eq!(reply.title, "Thread in #general");
    assert_eq!(reply.channel, None);
    assert_eq!(
        reply.note.as_deref(),
        Some("#general is archived, so this thread cannot be opened.")
    );
}

/// Nothing opens it: all of its text is there, lines kept, to read and copy.
#[tokio::test(start_paused = true)]
async fn a_draft_of_an_unknown_conversation_gives_its_whole_text() {
    let r = start(Shared::plain()).await;
    let long = format!("first  line\n{}", "word ".repeat(80).trim_end());
    save(&r, "C404", &long);
    save(&r, "C1", "sendable");
    let v = drafts(&r).await;
    let unknown = row(&v, "C404").unwrap();
    assert_eq!(unknown.title, "Unknown conversation");
    assert_eq!(unknown.full.as_deref(), Some(long.as_str()));
    assert_eq!(row(&v, "C1").unwrap().full, None);
}

/// Saves `text` as the draft of `channel` and sends it, which Slack refuses as archived.
async fn refused_as_archived(r: &Run, channel: &str, text: &str) -> u64 {
    *r.s.post_error.lock().unwrap() = Some("is_archived");
    save(r, channel, text);
    r.send(Command::Send {
        channel: channel.into(),
        thread_ts: None,
        text: text.into(),
        broadcast: false,
    });
    let failed = |v: &ViewState| {
        v.messages
            .iter()
            .find(|m| m.send_state == SendState::Failed)
            .and_then(|m| m.local_id)
    };
    let v = r.until(|v| failed(v).is_some()).await;
    r.settle().await;
    failed(&v).unwrap()
}

#[tokio::test(start_paused = true)]
async fn a_message_refused_as_archived_keeps_its_draft_also_when_discarded() {
    let r = start(Shared::plain()).await;
    r.open("C1").await;
    let local_id = refused_as_archived(&r, "C1", "never sent").await;
    r.until(|v| v.is_archived("C1")).await;
    let v = drafts(&r).await;
    assert_eq!(rows(&v).len(), 1);
    let kept = row(&v, "C1").unwrap();
    assert_eq!(
        (kept.full.as_deref(), kept.can_send),
        (Some("never sent"), false)
    );
    r.send(Command::DiscardFailed { local_id });
    r.settle().await;
    let v = r.core.view();
    assert_eq!(row(&v, "C1").unwrap().text, "never sent");
}

/// A DM stays writable: retrying takes the draft out of the list, and success removes it.
#[tokio::test(start_paused = true)]
async fn a_retry_that_works_removes_the_draft() {
    let r = start(Shared::plain()).await;
    r.open("D1").await;
    let local_id = refused_as_archived(&r, "D1", "try again").await;
    let v = drafts(&r).await;
    assert_eq!(rows(&v).len(), 1);
    assert!(row(&v, "D1").unwrap().can_send);
    r.s.post_ok.store(true, Ordering::SeqCst);
    r.send(Command::RetrySend { local_id });
    r.until(|v| rows(v).is_empty()).await;
    // Gone from the cache too: a blank save changes nothing.
    r.settle().await;
    assert!(!r.core.view().drafts.contains_key("D1"));
}
