//! Send, edit, retry and schedule as `rich_text` blocks (phase 8 T2b, D1, D2), against the
//! shared fake source with paused tokio time. No network.

mod pins_support;

use chrono::{Duration, TimeZone, Utc};
use pins_support::*;
use slack_api::{Event, Message, RichTextBlock};
use slack_core::*;
use slack_store::{MessageRecord, Store};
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

fn para(inlines: Vec<Inline>) -> Doc {
    Doc {
        blocks: vec![DocBlock::Paragraph(inlines)],
    }
}

/// "hi *there* & you".
fn hello() -> Doc {
    para(vec![text("hi "), bold("there"), text(" & you")])
}

fn blocks_of(doc: &Doc) -> Vec<RichTextBlock> {
    doc.to_blocks(&CustomEmoji::default())
}

fn send_doc(doc: Doc) -> Command {
    Command::SendDoc {
        conversation: "C1".into(),
        thread: None,
        doc,
        broadcast: false,
    }
}

fn is_uuid_v4(id: &str) -> bool {
    let b = id.as_bytes();
    id.len() == 36
        && [8, 13, 18, 23].iter().all(|&i| b[i] == b'-')
        && b[14] == b'4'
        && b"89ab".contains(&b[19])
        && id
            .chars()
            .filter(|c| *c != '-')
            .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
}

/// The local ids of the pending and failed rows shown.
fn local_rows(v: &ViewState) -> Vec<u64> {
    v.messages.iter().filter_map(|m| m.local_id).collect()
}

fn blocks_json(v: serde_json::Value) -> Vec<RichTextBlock> {
    serde_json::from_value(v).unwrap()
}

/// History where T4 is your own message carrying `rich_text` blocks.
fn own_rich(rich_text: Vec<RichTextBlock>, text: &str) -> Shared {
    let s = Shared::plain();
    s.history.lock().unwrap()[3] = Message {
        ts: T4.into(),
        user: Some(ME.into()),
        text: text.into(),
        rich_text,
        ..Default::default()
    };
    s
}

#[tokio::test(start_paused = true)]
async fn send_doc_posts_blocks_with_client_msg_id() {
    let s = Shared::plain();
    s.post_ok.store(true, Ordering::SeqCst);
    let r = start(s).await;
    r.open("C1").await;
    r.send(send_doc(hello()));
    r.until(|v| v.messages.iter().any(|m| m.ts == "1700000901.000000"))
        .await;
    r.send(send_doc(hello()));
    let v = r
        .until(|v| v.messages.iter().any(|m| m.ts == "1700000902.000000"))
        .await;
    let posts = r.s.block_posts.lock().unwrap().clone();
    assert_eq!(posts.len(), 2);
    assert_eq!(posts[0].channel, "C1");
    assert_eq!(posts[0].blocks, blocks_of(&hello()));
    assert!(
        is_uuid_v4(&posts[0].client_msg_id),
        "{}",
        posts[0].client_msg_id
    );
    assert_ne!(posts[0].client_msg_id, posts[1].client_msg_id);
    // Blocks only: the text call is never made.
    assert!(r.s.posts.lock().unwrap().is_empty());
    assert!(local_rows(&v).is_empty());
    // An empty document sends nothing.
    r.send(send_doc(para(vec![text("   ")])));
    r.settle().await;
    assert_eq!(r.s.block_posts.lock().unwrap().len(), 2);
}

#[tokio::test(start_paused = true)]
async fn send_doc_echo_matches_by_client_msg_id() {
    let s = Shared::plain();
    s.post_ok.store(true, Ordering::SeqCst);
    s.post_hold.store(true, Ordering::SeqCst);
    let r = start(s).await;
    r.open("C1").await;
    let same = para(vec![text("same")]);
    r.send(send_doc(same.clone()));
    r.send(send_doc(same.clone()));
    // Both pending rows show the document's mrkdwn.
    let v = r.until(|v| local_rows(v).len() == 2).await;
    let own: Vec<_> = v.messages.iter().filter(|m| m.local_id.is_some()).collect();
    assert!(own.iter().all(|m| m.edit_text.as_deref() == Some("same")));
    r.until(|_| r.s.block_posts.lock().unwrap().len() == 2)
        .await;
    let second = r.s.block_posts.lock().unwrap()[1].client_msg_id.clone();
    let echo = |ts: &str, id: &str| Event::Message {
        channel: "C1".into(),
        message: Message {
            ts: ts.into(),
            user: Some(ME.into()),
            text: "same".into(),
            client_msg_id: Some(id.into()),
            ..Default::default()
        },
    };
    // The second send's echo comes first: by its id it hides the second row, though the
    // first has the same text.
    r.event(echo("1700000902.000000", &second));
    let v = r
        .until(|v| v.messages.iter().any(|m| m.ts == "1700000902.000000"))
        .await;
    assert_eq!(local_rows(&v), [1]);
    // Another client's message with the same text is not this send.
    r.event(echo("1700000980.000000", "another-client-id"));
    let v = r
        .until(|v| v.messages.iter().any(|m| m.ts == "1700000980.000000"))
        .await;
    assert_eq!(local_rows(&v), [1]);
    // Slack answers: each shows once.
    r.s.post_hold.store(false, Ordering::SeqCst);
    r.s.post_release.notify_waiters();
    let v = r.until(|v| local_rows(v).is_empty()).await;
    for ts in ["1700000901.000000", "1700000902.000000"] {
        assert_eq!(v.messages.iter().filter(|m| m.ts == ts).count(), 1, "{ts}");
    }
}

/// Slack took the post but its answer lacks the ts: it is sent, never offered again, and shows
/// once when a page or the echo has it.
#[tokio::test(start_paused = true)]
async fn a_post_without_a_ts_is_sent_and_shows_once() {
    let s = Shared::plain();
    s.post_ok.store(true, Ordering::SeqCst);
    s.post_unnamed.store(true, Ordering::SeqCst);
    let r = start(s).await;
    r.open("C1").await;
    let sent = |n: usize, ts: &str| Message {
        ts: ts.into(),
        user: Some(ME.into()),
        text: "hi".into(),
        client_msg_id: Some(r.s.block_posts.lock().unwrap()[n].client_msg_id.clone()),
        ..Default::default()
    };
    r.s.post_hold.store(true, Ordering::SeqCst);
    r.send(send_doc(hello()));
    r.until(|_| r.s.block_posts.lock().unwrap().len() == 1)
        .await;
    // The page asked for after the answer has it.
    let first = sent(0, "1700000901.000000");
    r.s.history.lock().unwrap().push(first);
    r.s.post_hold.store(false, Ordering::SeqCst);
    r.s.post_release.notify_waiters();
    let shows = |v: &ViewState, ts: &str| v.messages.iter().filter(|m| m.ts == ts).count();
    let v = r.until(|v| shows(v, "1700000901.000000") == 1).await;
    assert!(local_rows(&v).is_empty());
    // The page does not have it yet: the row waits for the echo, not failed.
    r.send(send_doc(hello()));
    r.settle().await;
    let v = r.until(|v| local_rows(v).len() == 1).await;
    assert!(v.messages.iter().all(|m| m.send_state != SendState::Failed));
    r.event(Event::Message {
        channel: "C1".into(),
        message: sent(1, "1700000902.000000"),
    });
    let v = r.until(|v| shows(v, "1700000902.000000") == 1).await;
    assert!(local_rows(&v).is_empty());
    assert_eq!(r.s.block_posts.lock().unwrap().len(), 2);
}

#[tokio::test(start_paused = true)]
async fn retry_resends_blocks_with_same_client_msg_id() {
    let r = start(Shared::plain()).await;
    r.open("C1").await;
    r.send(send_doc(hello()));
    let v = r
        .until(|v| v.messages.iter().any(|m| m.send_state == SendState::Failed))
        .await;
    let local_id = local_rows(&v)[0];
    r.s.post_ok.store(true, Ordering::SeqCst);
    r.send(Command::RetrySend { local_id });
    r.until(|v| local_rows(v).is_empty()).await;
    let posts = r.s.block_posts.lock().unwrap().clone();
    assert_eq!(posts.len(), 2);
    assert_eq!(posts[1], posts[0]);
}

#[tokio::test(start_paused = true)]
async fn edit_doc_sends_update_blocks() {
    let r = start(own_rich(vec![], "before")).await;
    r.open("C1").await;
    let row = |v: &ViewState| {
        v.messages
            .iter()
            .find(|m| m.ts == T4)
            .map(|m| (m.edit_text.clone(), m.edited))
    };
    r.send(Command::EditDoc {
        conversation: "C1".into(),
        ts: T4.into(),
        doc: hello(),
    });
    let v = r
        .until(|v| row(v) == Some((Some("hi *there* & you".into()), true)))
        .await;
    assert_eq!(
        v.messages.iter().find(|m| m.ts == T4).unwrap().edit_doc,
        Some(hello())
    );
    r.settle().await;
    assert_eq!(
        *r.s.block_updates.lock().unwrap(),
        [("C1".to_string(), T4.to_string(), blocks_of(&hello()))]
    );
    // A refusal puts the old version back.
    r.s.update_fail.store(true, Ordering::SeqCst);
    r.send(Command::EditDoc {
        conversation: "C1".into(),
        ts: T4.into(),
        doc: para(vec![text("refused")]),
    });
    r.until(|_| r.s.block_updates.lock().unwrap().len() == 2)
        .await;
    let v = r
        .until(|v| row(v) == Some((Some("hi *there* & you".into()), true)))
        .await;
    assert_eq!(
        v.messages.iter().find(|m| m.ts == T4).unwrap().edit_doc,
        Some(hello())
    );
}

#[tokio::test(start_paused = true)]
async fn edit_opens_from_blocks_when_present() {
    let rich = blocks_json(serde_json::json!([{
        "type": "rich_text",
        "block_id": "b1",
        "elements": [{"type": "rich_text_section", "elements": [
            {"type": "text", "text": "hey ", "style": {"bold": true}},
            {"type": "text", "text": "you", "style": {"underline": true}}
        ]}]
    }]));
    let r = start(own_rich(rich.clone(), "*hey* you")).await;
    let v = r.open("C1").await;
    let doc = |ts: &str| {
        v.messages
            .iter()
            .find(|m| m.ts == ts)
            .unwrap()
            .edit_doc
            .clone()
    };
    // Blocks keep what the text loses (underline).
    assert_eq!(doc(T4), Some(Doc::from_blocks(&rich)));
    assert!(matches!(
        &doc(T4).unwrap().blocks[0],
        DocBlock::Paragraph(i) if matches!(&i[1], Inline::Text { style, .. } if style.underline)
    ));
    // Someone else's message has none; your text-only message opens from its text.
    assert_eq!(doc(T3), None);
    let r = start(own_rich(vec![], "*hey* you")).await;
    let v = r.open("C1").await;
    let row = v.messages.iter().find(|m| m.ts == T4).unwrap();
    assert_eq!(row.edit_doc, Some(Doc::from_mrkdwn("*hey* you")));
    assert_eq!(row.edit_doc, Some(edit_doc(&[], "*hey* you")));
}

#[tokio::test(start_paused = true)]
async fn edit_keeps_unknown_elements() {
    let date = serde_json::json!({
        "type": "date",
        "timestamp": 1_700_000_000,
        "format": "{date_short}",
        "fallback": "Nov 14"
    });
    let rich = blocks_json(serde_json::json!([{
        "type": "rich_text",
        "elements": [{"type": "rich_text_section", "elements": [
            {"type": "text", "text": "due "},
            date.clone()
        ]}]
    }]));
    let r = start(own_rich(rich, "due Nov 14")).await;
    let v = r.open("C1").await;
    let mut doc = v
        .messages
        .iter()
        .find(|m| m.ts == T4)
        .unwrap()
        .edit_doc
        .clone()
        .unwrap();
    // The user adds a word in front; the date element goes back as Slack sent it.
    let DocBlock::Paragraph(inlines) = &mut doc.blocks[0] else {
        panic!("{doc:?}")
    };
    inlines.insert(0, text("now "));
    r.send(Command::EditDoc {
        conversation: "C1".into(),
        ts: T4.into(),
        doc,
    });
    r.until(|_| !r.s.block_updates.lock().unwrap().is_empty())
        .await;
    let sent = r.s.block_updates.lock().unwrap()[0].2.clone();
    let json = serde_json::to_value(&sent).unwrap();
    let elements = &json[0]["elements"][0]["elements"];
    assert_eq!(elements.as_array().unwrap().last().unwrap(), &date);
}

/// A message with Block Kit blocks beside its text would lose them on a save: it is not edited,
/// and Up in the composer takes the one before it.
#[tokio::test(start_paused = true)]
async fn message_with_other_blocks_is_not_edited() {
    let s = own_rich(vec![], "plain");
    s.history.lock().unwrap()[3].blocks =
        Some(vec![slack_api::Block::Header { text: "Kit".into() }]);
    let r = start(s).await;
    let v = r.open("C1").await;
    let row = v.messages.iter().find(|m| m.ts == T4).unwrap();
    assert!(row.is_own);
    assert_eq!(row.edit_doc, None);
    assert_ne!(v.last_own_ts.as_deref(), Some(T4));
}

/// Tomorrow 9:00 UTC (the fake runs in UTC).
fn tomorrow_nine() -> i64 {
    let d = Utc::now().date_naive() + Duration::days(1);
    Utc.from_utc_datetime(&d.and_hms_opt(9, 0, 0).unwrap())
        .timestamp()
}

#[tokio::test(start_paused = true)]
async fn schedule_doc_sends_blocks() {
    let r = start(Shared::plain()).await;
    r.open("C1").await;
    r.send(Command::Scheduled(ScheduledCommand::ScheduleDoc {
        conversation: "C1".into(),
        thread: Some(T2.into()),
        doc: hello(),
        post_at: tomorrow_nine(),
    }));
    let v = r.until(|v| v.composer_cleared.is_some()).await;
    let c = v.composer_cleared.clone().unwrap();
    assert_eq!(c.key, format!("C1:{T2}"));
    assert_eq!(c.doc, Some(hello()));
    assert_eq!(c.text, hello().to_draft());
    assert_eq!(
        *r.s.sched_blocks.lock().unwrap(),
        [("C1".to_string(), blocks_of(&hello()), Some(T2.to_string()))]
    );
    // No text call.
    assert!(writes_text(&r).is_empty());
    assert_eq!(r.until(|v| v.scheduled_count == 1).await.scheduled_count, 1);
}

#[tokio::test(start_paused = true)]
async fn send_now_keeps_blocks_and_deletes_after_post() {
    let s = Shared::plain();
    s.post_ok.store(false, Ordering::SeqCst);
    let r = start(s).await;
    r.open("C1").await;
    r.send(Command::Scheduled(ScheduledCommand::ScheduleDoc {
        conversation: "C1".into(),
        thread: Some(T2.into()),
        doc: hello(),
        post_at: tomorrow_nine(),
    }));
    r.until(|v| v.scheduled_count == 1).await;
    let delete = || {
        let log = r.s.sched_log.lock().unwrap();
        log.iter().filter(|l| l.starts_with("delete ")).count()
    };
    // A lost answer deletes nothing.
    r.send(Command::Scheduled(ScheduledCommand::SendScheduledNow {
        channel: "C1".into(),
        id: "Qblocks1".into(),
    }));
    r.until(|v| {
        v.toast
            .as_ref()
            .is_some_and(|t| t.text.contains("may have been sent"))
    })
    .await;
    assert_eq!(delete(), 0);
    r.s.post_ok.store(true, Ordering::SeqCst);
    r.send(Command::Scheduled(ScheduledCommand::SendScheduledNow {
        channel: "C1".into(),
        id: "Qblocks1".into(),
    }));
    r.until(|v| v.toast.as_ref().is_some_and(|t| t.text == "Message sent"))
        .await;
    let posts = r.s.block_posts.lock().unwrap();
    assert_eq!(posts.len(), 2);
    assert_eq!(posts[1].blocks, blocks_of(&hello()));
    // Slack drops a second post under one id.
    assert_eq!(posts[1].client_msg_id, posts[0].client_msg_id);
    assert_eq!(posts[1].thread_ts.as_deref(), Some(T2));
    assert_eq!(delete(), 1);
    assert!(r.s.posts.lock().unwrap().is_empty());
}

/// The text schedule calls.
fn writes_text(r: &Run) -> Vec<String> {
    let log = r.s.sched_log.lock().unwrap();
    log.iter()
        .filter(|l| l.starts_with("schedule "))
        .cloned()
        .collect()
}

#[tokio::test(start_paused = true)]
async fn new_message_sends_doc() {
    let s = Shared::plain();
    s.post_ok.store(true, Ordering::SeqCst);
    let r = start(s).await;
    r.send(Command::OpenDmAndSendDoc {
        users: vec!["U1".into()],
        doc: hello(),
    });
    r.until(|v| v.selected.as_deref() == Some("D1")).await;
    r.until(|_| r.s.block_posts.lock().unwrap().len() == 1)
        .await;
    let post = r.s.block_posts.lock().unwrap()[0].clone();
    assert_eq!(post.channel, "D1");
    assert_eq!(post.blocks, blocks_of(&hello()));
    assert!(r.s.posts.lock().unwrap().is_empty());
}

/// Attaches one small file to C1's composer and waits for its upload.
async fn attach(r: &Run) {
    r.send(Command::AttachBytes {
        key: "C1".into(),
        name: Some("a.txt".into()),
        bytes: b"hello".to_vec(),
        mime: "text/plain".into(),
    });
    r.until(|v| {
        v.pending_files.get("C1").is_some_and(|s| {
            s.files.len() == 1 && s.files[0].progress.is_none() && s.files[0].failed.is_none()
        })
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn send_with_files_uses_mrkdwn_comment() {
    let r = start(Shared::plain()).await;
    r.open("C1").await;
    attach(&r).await;
    r.send(send_doc(hello()));
    r.until(|_| !r.s.completed.lock().unwrap().is_empty()).await;
    assert_eq!(
        *r.s.completed.lock().unwrap(),
        [("C1".to_string(), Some(hello().to_mrkdwn()))]
    );
    assert_eq!(hello().to_mrkdwn(), "hi *there* &amp; you");
    assert!(r.s.block_posts.lock().unwrap().is_empty());
    // Only a message without files can be taken back.
    r.send(Command::TakeBack("C1".into()));
    r.settle().await;
    let v = r.core.view();
    assert_eq!((v.taken_back, v.composer_restores.len()), (0, 0));
}

#[tokio::test(start_paused = true)]
async fn failed_send_restores_doc() {
    let s = Shared::plain();
    s.complete_fail.store(true, Ordering::SeqCst);
    let r = start(s).await;
    r.open("C1").await;
    attach(&r).await;
    r.send(send_doc(hello()));
    let v = r.until(|v| !v.composer_restores.is_empty()).await;
    let back = v.composer_restores.last().unwrap().clone();
    assert_eq!(back.key, "C1");
    assert_eq!(back.doc, Some(hello()));
    assert_eq!(back.text, hello().to_draft());
    // Into an empty field, or one still holding it; else after what was typed since.
    let typed = para(vec![text("next")]);
    assert_eq!(merge_restore_doc(&Doc::default(), &hello()), hello());
    assert_eq!(merge_restore_doc(&hello(), &hello()), hello());
    assert_eq!(merge_restore_doc(&typed, &Doc::default()), typed);
    let merged = merge_restore_doc(&typed, &hello());
    assert_eq!(
        merged.blocks,
        [
            typed.blocks[0].clone(),
            DocBlock::Paragraph(vec![]),
            hello().blocks[0].clone()
        ]
    );
}

#[tokio::test(start_paused = true)]
async fn draft_round_trips_doc() {
    let r = start(Shared::plain()).await;
    r.open("C1").await;
    let doc = Doc {
        blocks: vec![
            DocBlock::Paragraph(vec![
                bold("ping"),
                text(" "),
                Inline::User("U1".into(), Default::default()),
                text(" *not bold* "),
                Inline::Emoji {
                    name: "wave".into(),
                    skin_tone: Some(3),
                    style: Default::default(),
                },
            ]),
            DocBlock::List {
                ordered: false,
                indent: 0,
                offset: 0,
                border: false,
                items: vec![vec![text("one")], vec![text("two")]],
            },
        ],
    };
    r.send(Command::SaveDraft {
        key: "C1".into(),
        text: doc.to_draft(),
    });
    let v = r.until(|v| v.drafts.contains_key("C1")).await;
    assert_eq!(Doc::from_draft(&v.drafts["C1"]), doc);
    // Underline is the one thing a draft drops (D2).
    let underlined = para(vec![Inline::Text {
        text: "u".into(),
        style: Style {
            underline: true,
            ..Style::default()
        },
    }]);
    assert_eq!(
        Doc::from_draft(&underlined.to_draft()),
        para(vec![text("u")])
    );
}

#[test]
fn message_record_keeps_rich_text() {
    let rich = serde_json::json!([{
        "type": "rich_text",
        "elements": [{"type": "rich_text_section", "elements": [
            {"type": "text", "text": "hi", "style": {"underline": true}}
        ]}]
    }]);
    let rec = MessageRecord {
        root: None,
        channel: "C1".into(),
        ts: T1.into(),
        user: Some(ME.into()),
        text: "hi".into(),
        edited: false,
        reply_count: 0,
        subtype: None,
        author_name: None,
        bot_id: None,
        app_id: None,
        bot: None,
        thread_ts: None,
        latest_reply: None,
        reply_users: Vec::new(),
        reactions: vec![],
        files: vec![],
        files_deleted: false,
        attachments: vec![],
        blocks: vec![],
        pinned_to: vec![],
        rich_text: rich.as_array().unwrap().clone(),
    };
    let store = Store::open_in_memory().unwrap();
    store
        .put_messages("C1", std::slice::from_ref(&rec))
        .unwrap();
    let back = store.latest_messages("C1", 10).unwrap();
    assert_eq!(back, std::slice::from_ref(&rec));
    // What the edit loads from it.
    assert_eq!(
        edit_doc(&back[0].rich_text, "hi"),
        Doc::from_blocks(&blocks_json(rich))
    );
}

/// The demo serves blocks: a sent document stores them (so its edit opens from them), an
/// edit replaces them and a schedule goes through.
#[tokio::test(start_paused = true)]
async fn demo_sends_edits_and_schedules_docs() {
    let core = Core::start_demo_in_runtime(false, DemoWorkspace::Main, chrono_tz::UTC, || {});
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    let channel = core.view().selected.clone().unwrap();
    let underlined = para(vec![
        bold("demo"),
        Inline::Text {
            text: " u".into(),
            style: Style {
                underline: true,
                ..Style::default()
            },
        },
    ]);
    core.send(Command::SendDoc {
        conversation: channel.clone(),
        thread: None,
        doc: underlined.clone(),
        broadcast: false,
    });
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    let v = core.view();
    let sent = v
        .messages
        .iter()
        .rfind(|m| m.is_own && m.local_id.is_none())
        .unwrap();
    assert_eq!(sent.edit_doc, Some(underlined.clone()));
    assert_eq!(sent.edit_text.as_deref(), Some("*demo* u"));
    let ts = sent.ts.clone();
    core.send(Command::EditDoc {
        conversation: channel.clone(),
        ts: ts.clone(),
        doc: hello(),
    });
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    let v = core.view();
    let edited = v.messages.iter().find(|m| m.ts == ts).unwrap();
    assert_eq!(
        (edited.edit_doc.clone(), edited.edited),
        (Some(hello()), true)
    );
    core.send(Command::Scheduled(ScheduledCommand::ScheduleDoc {
        conversation: channel,
        thread: None,
        doc: hello(),
        post_at: tomorrow_nine(),
    }));
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    assert!(core.view().composer_cleared.is_some());
}

/// Sends an edit of T4 that Slack refuses and waits for the old text to come back.
async fn refused_edit(r: &Run, doc: Doc) -> std::sync::Arc<ViewState> {
    r.s.update_fail.store(true, Ordering::SeqCst);
    let calls = r.s.block_updates.lock().unwrap().len();
    r.send(Command::EditDoc {
        conversation: "C1".into(),
        ts: T4.into(),
        doc,
    });
    r.until(|_| r.s.block_updates.lock().unwrap().len() == calls + 1)
        .await;
    r.until(|v| v.failed_edit("C1", T4).is_some()).await
}

/// #93: what was typed is kept, and the row shows its old text again.
#[tokio::test(start_paused = true)]
async fn a_refused_edit_keeps_what_was_typed() {
    let r = start(own_rich(vec![], "before")).await;
    r.open("C1").await;
    let typed = para(vec![bold("typed")]);
    let v = refused_edit(&r, typed.clone()).await;
    assert_eq!(v.failed_edit("C1", T4).unwrap().doc, typed);
    let row = v.messages.iter().find(|m| m.ts == T4).unwrap();
    assert_eq!(row.edit_text.as_deref(), Some("before"));
    // A second refusal is a new one.
    let first = v.failed_edit("C1", T4).unwrap().seq;
    r.send(Command::EditDoc {
        conversation: "C1".into(),
        ts: T4.into(),
        doc: hello(),
    });
    let v = r
        .until(|v| v.failed_edit("C1", T4).is_some_and(|f| f.seq != first))
        .await;
    assert_eq!(v.failed_edit("C1", T4).unwrap().doc, hello());
}

#[tokio::test(start_paused = true)]
async fn a_kept_edit_goes_when_dropped_or_saved_again() {
    let r = start(own_rich(vec![], "before")).await;
    r.open("C1").await;
    refused_edit(&r, hello()).await;
    r.send(Command::DropFailedEdit {
        channel: "C1".into(),
        ts: T4.into(),
    });
    r.until(|v| v.failed_edit("C1", T4).is_none()).await;
    refused_edit(&r, hello()).await;
    r.s.update_fail.store(false, Ordering::SeqCst);
    r.send(Command::EditDoc {
        conversation: "C1".into(),
        ts: T4.into(),
        doc: hello(),
    });
    r.until(|v| v.failed_edit("C1", T4).is_none()).await;
}

/// The message is on Slack though the answer never came: the list of messages shows it with
/// the row's `client_msg_id`.
#[tokio::test(start_paused = true)]
async fn a_message_found_in_history_after_a_restart_is_no_failed_row() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("cache.sqlite");
    let r = start_with(Shared::plain(), Store::open(&path).unwrap()).await;
    r.open("C1").await;
    r.send(send_doc(hello()));
    r.send(send_doc(para(vec![text("lost")])));
    r.until(|_| r.s.block_posts.lock().unwrap().len() == 2)
        .await;
    r.settle().await;
    let ids: Vec<String> = {
        let posts = r.s.block_posts.lock().unwrap();
        posts.iter().map(|p| p.client_msg_id.clone()).collect()
    };
    drop(r);

    let s = Shared::plain();
    s.history.lock().unwrap()[3].client_msg_id = Some(ids[0].clone());
    s.post_ok.store(true, Ordering::SeqCst);
    let r = start_with(s, Store::open(&path).unwrap()).await;
    r.send(Command::OpenChannel("C1".into()));
    let v = r
        .until(|v| v.messages.len() == 5 && local_rows(v).len() == 1)
        .await;
    let last = v.messages.last().unwrap();
    assert_eq!(last.edit_text.as_deref(), Some("lost"));
    // A retry sends the same document under the same id.
    r.send(Command::RetrySend {
        local_id: local_rows(&v)[0],
    });
    r.until(|v| local_rows(v).is_empty() && v.messages.len() == 5)
        .await;
    r.settle().await;
    let posts = r.s.block_posts.lock().unwrap().clone();
    assert_eq!(posts.len(), 1);
    assert_eq!(posts[0].client_msg_id, ids[1]);
    assert_eq!(posts[0].blocks, blocks_of(&para(vec![text("lost")])));
    assert!(Store::open(&path).unwrap().outbox().unwrap().is_empty());
    drop(r);
}
