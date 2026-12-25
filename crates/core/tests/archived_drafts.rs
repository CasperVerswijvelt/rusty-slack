//! Drafts of archived channels: the Drafts list keeps their name and text. Fake source, paused
//! tokio time.

mod pins_support;

use pins_support::*;
use slack_api::Event;
use slack_core::*;
use slack_store::Store;

const GONE: &str = "This conversation is not available.";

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

fn send_text(r: &Run, channel: &str, text: &str) {
    save(r, channel, text);
    r.send(Command::Send {
        channel: channel.into(),
        thread_ts: None,
        text: text.into(),
        broadcast: false,
    });
}

/// Slack answers the next posts that the channel is archived.
fn refusing(r: &Run) {
    *r.s.post_error.lock().unwrap() = Some("is_archived");
}

/// The view once `n` messages were handed back, with no local row left of them.
async fn handed_back(r: &Run, n: usize) -> std::sync::Arc<ViewState> {
    r.until(|v| v.composer_restores.len() == n).await;
    r.settle().await;
    let v = r.core.view();
    let thread = v.thread.iter().flat_map(|t| t.rows.iter());
    assert!(
        v.messages
            .iter()
            .chain(thread)
            .all(|m| m.local_id.is_none())
    );
    assert_eq!(v.toast.as_ref().map(|t| t.text.as_str()), Some(GONE));
    v
}

fn back(v: &ViewState) -> Vec<(&str, &str)> {
    let list = v.composer_restores.iter();
    list.map(|r| (r.key.as_str(), r.text.as_str())).collect()
}

/// The app saves the box a while after it has the text: until then the cache holds it, joined
/// with what the box had, and its outbox row is gone.
#[tokio::test(start_paused = true)]
async fn a_message_handed_back_is_in_the_stored_draft_before_its_row_goes() {
    let name = format!("slack-core-handed-back-{}.sqlite", std::process::id());
    let path = std::env::temp_dir().join(name);
    let _ = std::fs::remove_file(&path);
    let r = start_with(Shared::plain(), Store::open(&path).unwrap()).await;
    r.open("C1").await;
    refusing(&r);
    send_text(&r, "C1", "first");
    send_text(&r, "C1", "second");
    save(&r, "C1", "typed on");
    let v = handed_back(&r, 2).await;
    assert_eq!(back(&v), [("C1", "first"), ("C1", "second")]);
    // Also once the wait of the last edit is over.
    tokio::time::sleep(std::time::Duration::from_secs(1)).await;
    r.core.flush_drafts();
    let store = Store::open(&path).unwrap();
    let stored = || {
        let drafts = store.drafts_timed().unwrap().into_iter();
        drafts.map(|d| (d.0, d.1)).collect::<Vec<_>>()
    };
    let all = Doc::from_draft("typed on\n\nfirst\n\nsecond").to_draft();
    assert_eq!(stored(), [("C1".to_string(), all.clone())]);
    assert!(store.outbox().unwrap().is_empty());
    // A box built now starts from the draft without them, and joins them itself.
    assert_eq!(v.drafts.get("C1").map(String::as_str), Some("typed on"));
    save(&r, "C1", &all);
    tokio::time::sleep(std::time::Duration::from_secs(1)).await;
    assert_eq!(stored(), [("C1".to_string(), all)]);
    drop((r, store));
    let _ = std::fs::remove_file(&path);
}

fn failed_id(v: &ViewState) -> Option<u64> {
    let failed = |m: &&std::sync::Arc<MessageRow>| m.send_state == SendState::Failed;
    v.messages.iter().find(failed).and_then(|m| m.local_id)
}

/// As when it is refused before sending: no failed row, the text goes to the box.
#[tokio::test(start_paused = true)]
async fn a_message_refused_as_archived_goes_back_to_its_box() {
    let r = start(Shared::plain()).await;
    r.open("C1").await;
    refusing(&r);
    send_text(&r, "C1", "never sent");
    let v = handed_back(&r, 1).await;
    assert_eq!(back(&v), [("C1", "never sent")]);
    assert!(v.is_archived("C1"));
}

#[tokio::test(start_paused = true)]
async fn a_refused_thread_reply_also_to_the_channel_goes_back() {
    let r = start(Shared::plain()).await;
    r.open("C1").await;
    refusing(&r);
    let doc = Doc::from_mrkdwn("a *reply*");
    r.send(Command::SendDoc {
        conversation: "C1".into(),
        thread: Some(T1.into()),
        doc: doc.clone(),
        broadcast: true,
    });
    let v = handed_back(&r, 1).await;
    let restore = v.composer_restores.last().unwrap();
    assert_eq!(restore.key, composer_key("C1", Some(T1)));
    assert_eq!(restore.doc.as_ref(), Some(&doc));
}

/// Both sent before the first answer: both come back, the older first.
#[tokio::test(start_paused = true)]
async fn two_refused_messages_come_back_in_order() {
    let r = start(Shared::plain()).await;
    r.open("C1").await;
    refusing(&r);
    send_text(&r, "C1", "first");
    send_text(&r, "C1", "second");
    let v = handed_back(&r, 2).await;
    assert_eq!(back(&v), [("C1", "first"), ("C1", "second")]);
}

#[tokio::test(start_paused = true)]
async fn a_refused_message_of_a_conversation_not_open_goes_back() {
    let r = start(Shared::plain()).await;
    r.open("D1").await;
    refusing(&r);
    send_text(&r, "C1", "elsewhere");
    let v = handed_back(&r, 1).await;
    assert_eq!(back(&v), [("C1", "elsewhere")]);
}

/// A DM stays writable. A retry of a message that failed for another reason, refused as
/// archived, leaves one copy too.
#[tokio::test(start_paused = true)]
async fn a_refused_retry_goes_back_to_its_box() {
    let r = start(Shared::plain()).await;
    r.open("D1").await;
    send_text(&r, "D1", "try again");
    let v = r.until(|v| failed_id(v).is_some()).await;
    refusing(&r);
    r.send(Command::RetrySend {
        local_id: failed_id(&v).unwrap(),
    });
    let v = handed_back(&r, 1).await;
    assert_eq!(back(&v), [("D1", "try again")]);
}

#[tokio::test(start_paused = true)]
async fn a_refused_gif_is_attached_again() {
    let r = start(Shared::plain()).await;
    r.open("C1").await;
    let url = "https://media0.giphy.example/1/200w.webp";
    r.send(Command::AttachGif {
        key: "C1".into(),
        tile: GifTile {
            gif: Gif {
                url: url.into(),
                alt: "gif".into(),
                width: 200,
                height: 150,
                bytes: 1000,
            },
            picture: MediaKey("demo:gif".into()),
        },
    });
    r.until(|v| v.pending_files.contains_key("C1")).await;
    refusing(&r);
    send_text(&r, "C1", "with a gif");
    let v = handed_back(&r, 1).await;
    assert_eq!(v.pending_files["C1"].gifs.len(), 1);
    assert_eq!(v.pending_files["C1"].gifs[0].tile.gif.url, url);
    assert!(back(&v)[0].1.ends_with("with a gif"));
    // Alone in its box too, the Drafts list has it: no box shows it there.
    let v = drafts(&r).await;
    let gif = row(&v, "C1").unwrap();
    assert_eq!((gif.text.as_str(), gif.can_send), ("", false));
    assert_eq!(gif.files_label().as_deref(), Some("1 GIF"));
    assert_ne!(gif.time, "Jan 1st, 1970");
    r.send(Command::DiscardPending { key: "C1".into() });
    let v = drafts(&r).await;
    assert!(row(&v, "C1").is_none());
}

/// The whole text of a draft that cannot be sent: links keep their URL, typed markers stay.
#[tokio::test(start_paused = true)]
async fn a_draft_that_cannot_be_sent_keeps_links_and_typed_markers() {
    let r = start(Shared::plain()).await;
    let text = |t: &str| Inline::Text {
        text: t.into(),
        style: Style::default(),
    };
    let link = |url: &str, label: Option<&str>| Inline::Link {
        url: url.into(),
        text: label.map(Into::into),
        style: Style::default(),
    };
    let doc = Doc {
        blocks: vec![
            DocBlock::Paragraph(vec![
                text("*keep* <this> & _that_ "),
                link("https://example.com/a", Some("the plan")),
                text(" "),
                link("https://example.com/b", None),
                text(" "),
                Inline::User("U1".into(), Style::default()),
            ]),
            DocBlock::List {
                ordered: true,
                indent: 0,
                offset: 0,
                border: false,
                items: vec![vec![text("one")], vec![text("~two~")]],
            },
            DocBlock::Quote(vec![text("said")]),
            DocBlock::code("a < b"),
        ],
    };
    save(&r, "C404", &doc.to_draft());
    let v = drafts(&r).await;
    assert_eq!(
        row(&v, "C404").unwrap().full.as_deref(),
        Some(
            "*keep* <this> & _that_ the plan (https://example.com/a) https://example.com/b @Ann\n\
             1. one\n2. ~two~\n> said\na < b"
        )
    );
}
