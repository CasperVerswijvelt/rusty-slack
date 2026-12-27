//! A rich text date, and any element shown as `[unsupported]`, stays what it was through every
//! way text comes back to a box: the stored draft, a restart, an undone send, a failed send and
//! a scheduled message that is edited. Fake source, paused tokio time, no network.

mod pins_support;

use chrono::{Duration, Utc};
use pins_support::*;
use serde_json::json;
use slack_api::ScheduledMessage;
use slack_core::*;
use slack_store::Store;
use std::sync::atomic::Ordering;

fn text(t: &str) -> Inline {
    Inline::Text {
        text: t.into(),
        style: Style::default(),
    }
}

fn bold(t: &str) -> Inline {
    Inline::Text {
        text: t.into(),
        style: Style {
            bold: true,
            ..Style::default()
        },
    }
}

fn date() -> Inline {
    Inline::Other(json!({"type": "date", "timestamp": 1_392_724_800, "format": "{date_num}"}))
}

/// "due <date> *now*".
fn dated() -> Doc {
    Doc {
        blocks: vec![DocBlock::Paragraph(vec![
            text("due "),
            date(),
            text(" "),
            bold("now"),
        ])],
    }
}

fn save(doc: &Doc) -> Command {
    Command::SaveDraft {
        key: "C1".into(),
        text: doc.to_draft(),
    }
}

fn send(doc: Doc) -> Command {
    Command::SendDoc {
        conversation: "C1".into(),
        thread: None,
        doc,
        broadcast: false,
    }
}

fn draft(v: &ViewState) -> Doc {
    v.drafts
        .get("C1")
        .map_or_else(Doc::default, |d| Doc::from_draft(d))
}

#[test]
fn a_draft_gives_unsupported_elements_back() {
    // Words that read as markers, a fence, a link and escapes.
    let hostile = Inline::Other(json!({
        "type": "date", "timestamp": 5, "format": "{date}",
        "fallback": "*a* _b_ ~c~ ```d``` <e|f> > \\g :wave: line\nbreak"
    }));
    let unknown = json!({"type": "rich_text_unknown", "n": [1, {"a": "`x`|>"}]});
    let doc = Doc {
        blocks: vec![
            DocBlock::Paragraph(vec![bold("b"), date(), hostile, date()]),
            DocBlock::Other(unknown.clone()),
            DocBlock::Quote(vec![date()]),
            DocBlock::List {
                ordered: false,
                indent: 0,
                offset: 0,
                border: false,
                items: vec![vec![date()]],
            },
            DocBlock::code("```"),
            DocBlock::Other(unknown),
        ],
    };
    let draft = doc.to_draft();
    assert_eq!(Doc::from_draft(&draft), doc, "draft was {draft:?}");
    // Typed words that look like the tokens stay text.
    let typed = Doc {
        blocks: vec![
            DocBlock::Paragraph(vec![text("<!element|{}>")]),
            DocBlock::Paragraph(vec![text("<!block|{}>")]),
        ],
    };
    assert_eq!(Doc::from_draft(&typed.to_draft()), typed);
}

#[tokio::test(start_paused = true)]
async fn a_stored_draft_keeps_its_date_over_a_restart() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("cache.sqlite");
    let r = start_with(Shared::plain(), Store::open(&path).unwrap()).await;
    r.open("C1").await;
    r.send(save(&dated()));
    r.until(|v| v.drafts.contains_key("C1")).await;
    r.core.flush_drafts();
    drop(r);
    let r = start_with(Shared::plain(), Store::open(&path).unwrap()).await;
    let v = r.open("C1").await;
    assert_eq!(draft(&v), dated());
}

/// The box gets the document. Quit before it saved one, and the next start has it as the draft.
#[tokio::test(start_paused = true)]
async fn an_undone_send_gives_the_date_back() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("cache.sqlite");
    let s = Shared::plain();
    s.post_ok.store(true, Ordering::SeqCst);
    let r = start_with(s, Store::open(&path).unwrap()).await;
    r.open("C1").await;
    r.send(send(dated()));
    r.until(|_| r.s.block_posts.lock().unwrap().len() == 1)
        .await;
    r.settle().await;
    r.send(Command::TakeBack("C1".into()));
    let v = r.until(|v| v.taken_back == 1).await;
    let back = v.composer_restores.last().unwrap().clone();
    assert_eq!(back.doc, Some(dated()));
    assert_eq!(Doc::from_draft(&back.text), dated());
    drop(r);
    let r = start_with(Shared::plain(), Store::open(&path).unwrap()).await;
    let v = r.open("C1").await;
    assert_eq!(draft(&v), dated());
}

#[tokio::test(start_paused = true)]
async fn a_failed_send_gives_the_date_back() {
    let s = Shared::plain();
    s.complete_fail.store(true, Ordering::SeqCst);
    let r = start(s).await;
    r.open("C1").await;
    r.send(Command::AttachBytes {
        key: "C1".into(),
        name: Some("a.txt".into()),
        bytes: b"hello".to_vec(),
        mime: "text/plain".into(),
    });
    r.until(|v| {
        v.pending_files
            .get("C1")
            .is_some_and(|s| s.files.iter().all(|f| f.progress.is_none()))
    })
    .await;
    r.send(send(dated()));
    let v = r.until(|v| !v.composer_restores.is_empty()).await;
    let back = v.composer_restores.last().unwrap().clone();
    assert_eq!(back.doc, Some(dated()));
    assert_eq!(Doc::from_draft(&back.text), dated());
}

/// The box of a scheduled message is filled from its blocks, and a save sends them.
#[tokio::test(start_paused = true)]
async fn an_edited_scheduled_message_keeps_its_date() {
    let s = Shared::plain();
    let custom = CustomEmoji::default();
    *s.scheduled.lock().unwrap() = vec![ScheduledMessage {
        id: "Qold".into(),
        channel: "C1".into(),
        post_at: (Utc::now() + Duration::days(1)).timestamp(),
        text: "due".into(),
        blocks: dated().to_blocks(&custom),
    }];
    let store = Store::open_in_memory().unwrap();
    store.put_scheduled_thread("Qold", "C1", "").unwrap();
    let r = start_with(s, store).await;
    r.send(Command::OpenView(ViewKind::Scheduled));
    let rows = |v: &ViewState| {
        let view = v.view.as_ref().and_then(|d| d.scheduled());
        view.map(|s| s.rows.clone()).unwrap_or_default()
    };
    let v = r.until(|v| rows(v).len() == 1).await;
    let held = rows(&v)[0].edit_doc.clone();
    assert_eq!(held, dated());
    r.send(Command::Scheduled(ScheduledCommand::EditScheduled {
        id: "Qold".into(),
        doc: held,
    }));
    r.until(|_| !r.s.sched_blocks.lock().unwrap().is_empty())
        .await;
    assert_eq!(
        r.s.sched_blocks.lock().unwrap()[0].1,
        dated().to_blocks(&custom)
    );
}
