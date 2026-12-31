//! A channel that was archived takes nothing: no call reaches Slack and what was made is kept.
//! Files, recordings and snippets are in `uploads/archived.rs`. Fake source, paused tokio time.

mod pins_support;

use chrono::Utc;
use pins_support::*;
use slack_api::{Event, ScheduledMessage};
use slack_core::*;
use std::sync::atomic::Ordering;

const GONE: &str = "This conversation is not available.";
const DAY: i64 = 86_400;

fn refused(v: &ViewState) -> bool {
    v.toast.as_ref().is_some_and(|t| t.text == GONE)
}

/// How many calls wrote to Slack.
fn writes(r: &Run) -> usize {
    let log = r.s.sched_log.lock().unwrap();
    r.s.posts.lock().unwrap().len()
        + r.s.block_posts.lock().unwrap().len()
        + r.s.command_calls.lock().unwrap().len()
        + r.s.calls.lock().unwrap().len()
        + log.iter().filter(|l| *l != "list").count()
}

async fn archive(r: &Run) {
    r.event(Event::ChannelArchived {
        channel: "C1".into(),
        archived: true,
    });
    r.until(|v| v.is_archived("C1")).await;
}

/// `cmd` is refused with the toast and no call.
async fn refuses(r: &Run, cmd: Command) -> std::sync::Arc<ViewState> {
    let (before, what) = (writes(r), format!("{cmd:?}"));
    r.send(Command::ShowToast { text: "-".into() });
    r.until(|v| v.toast.as_ref().is_some_and(|t| t.text == "-"))
        .await;
    r.send(cmd);
    let v = r.until(refused).await;
    r.settle().await;
    assert_eq!(writes(r), before, "{what}");
    v
}

#[tokio::test(start_paused = true)]
async fn typed_sends_are_refused_and_the_text_goes_back() {
    let r = start(Shared::plain()).await;
    r.open("C1").await;
    archive(&r).await;
    let send = |thread_ts: Option<&str>, broadcast| Command::Send {
        channel: "C1".into(),
        thread_ts: thread_ts.map(Into::into),
        text: "keep me".into(),
        broadcast,
    };
    let doc = Command::SendDoc {
        conversation: "C1".into(),
        thread: Some(T1.into()),
        doc: Doc::from_mrkdwn("keep me"),
        broadcast: true,
    };
    let cases = [
        (send(None, false), "C1".to_string()),
        (send(Some(T1), false), composer_key("C1", Some(T1))),
        (doc, composer_key("C1", Some(T1))),
    ];
    for (cmd, key) in cases {
        let v = refuses(&r, cmd).await;
        let back = v.composer_restores.last().unwrap();
        assert_eq!(back.key, key);
        // A document's text carries a marker in front.
        assert!(back.text.ends_with("keep me"), "{:?}", back.text);
        assert!(v.messages.iter().all(|m| m.local_id.is_none()));
    }
}

/// The app has cleared the box by then: a channel archived before it was ever opened.
#[tokio::test(start_paused = true)]
async fn a_send_to_a_conversation_no_longer_known_gives_the_text_back() {
    let r = start(Shared::plain()).await;
    let text = Command::Send {
        channel: "C404".into(),
        thread_ts: None,
        text: "keep me".into(),
        broadcast: false,
    };
    let doc = Command::SendDoc {
        conversation: "C404".into(),
        thread: Some(T1.into()),
        doc: Doc::from_mrkdwn("keep me"),
        broadcast: false,
    };
    let command = slash("C404", None, "/me keep me");
    let cases = [
        (text, "C404".to_string()),
        (doc, composer_key("C404", Some(T1))),
        (command, "C404".to_string()),
    ];
    for (cmd, key) in cases {
        let v = refuses(&r, cmd).await;
        let back = v.composer_restores.last().unwrap();
        assert_eq!(back.key, key);
        assert!(back.text.ends_with("keep me"), "{:?}", back.text);
    }
}

fn slash(conversation: &str, thread: Option<&str>, text: &str) -> Command {
    Command::RunSlash {
        conversation: conversation.into(),
        thread: thread.map(Into::into),
        doc: Doc::from_mrkdwn(text),
    }
}

/// `/me`, `/shrug` and the rest of what writes to the conversation, the server's commands too.
#[tokio::test(start_paused = true)]
async fn commands_that_write_are_refused_and_the_text_goes_back() {
    let r = start(Shared::plain()).await;
    r.open("C1").await;
    archive(&r).await;
    let commands = [
        "/me keep me",
        "/shrug keep me",
        "/remind keep me",
        "/gif keep me",
        "/topic keep me",
        "/invite <@U1>",
        "/leave",
    ];
    for thread in [None, Some(T1)] {
        for text in commands {
            let v = refuses(&r, slash("C1", thread, text)).await;
            let back = v.composer_restores.last().unwrap();
            assert_eq!(back.key, composer_key("C1", thread), "{text}");
            let word = text.split(' ').next().unwrap();
            assert!(back.text.contains(word), "{:?}", back.text);
        }
    }
}

#[tokio::test(start_paused = true)]
async fn commands_of_the_app_still_run() {
    let r = start(Shared::plain()).await;
    r.open("C1").await;
    archive(&r).await;
    let called = |start: &str| {
        let calls = r.s.calls.lock().unwrap();
        calls.iter().any(|c| c.starts_with(start))
    };
    r.send(slash("C1", None, "/away"));
    r.until(|_| called("presence away")).await;
    r.send(slash("C1", Some(T1), "/collapse"));
    r.until(|v| v.fold_all.is_some()).await;
    r.send(slash("C1", None, "/mute"));
    r.until(|_| called("pref ")).await;
}

#[tokio::test(start_paused = true)]
async fn a_failed_message_stays_failed() {
    let r = start(Shared::plain()).await;
    r.open("C1").await;
    r.send(Command::Send {
        channel: "C1".into(),
        thread_ts: None,
        text: "lost".into(),
        broadcast: false,
    });
    let failed = |v: &ViewState| {
        let failed = |m: &&std::sync::Arc<MessageRow>| m.send_state == SendState::Failed;
        v.messages.iter().find(failed).and_then(|m| m.local_id)
    };
    let v = r.until(|v| failed(v).is_some()).await;
    let local_id = failed(&v).unwrap();
    r.s.post_ok.store(true, Ordering::SeqCst);
    archive(&r).await;
    let v = refuses(&r, Command::RetrySend { local_id }).await;
    assert_eq!(failed(&v), Some(local_id));
}

#[tokio::test(start_paused = true)]
async fn a_gif_stays_attached() {
    let s = Shared::plain();
    s.post_ok.store(true, Ordering::SeqCst);
    let r = start(s).await;
    r.open("C1").await;
    let url = "https://media0.giphy.example/1/200w.webp";
    r.send(Command::Gif(GifCommand::Attach {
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
    }));
    r.until(|v| v.pending_files.contains_key("C1")).await;
    archive(&r).await;
    let v = refuses(
        &r,
        Command::Send {
            channel: "C1".into(),
            thread_ts: None,
            text: "with a gif".into(),
            broadcast: false,
        },
    )
    .await;
    assert!(v.pending_files.contains_key("C1"));
    assert_eq!(v.composer_restores.last().unwrap().text, "with a gif");
}

#[tokio::test(start_paused = true)]
async fn forwards_and_shared_links_are_refused() {
    let r = start(Shared::plain()).await;
    r.open("C1").await;
    archive(&r).await;
    refuses(
        &r,
        Command::Share(ShareCommand::Message {
            channel: "C1".into(),
            ts: T1.into(),
            to: "C1".into(),
            // A typed note is kept and the toast says so: tests/share.rs.
            note: String::new(),
        }),
    )
    .await;
    refuses(
        &r,
        Command::Share(ShareCommand::Link {
            to: "C1".into(),
            url: "https://example.com/".into(),
            note: String::new(),
        }),
    )
    .await;
}

#[tokio::test(start_paused = true)]
async fn scheduled_messages_are_refused_but_can_be_deleted() {
    let s = Shared::plain();
    let at = Utc::now().timestamp() + DAY;
    *s.scheduled.lock().unwrap() = vec![ScheduledMessage {
        id: "Qold".into(),
        channel: "C1".into(),
        post_at: at,
        text: "old".into(),
        blocks: Vec::new(),
    }];
    let store = slack_store::Store::open_in_memory().unwrap();
    store.put_scheduled_thread("Qold", "C1", "").unwrap();
    let r = start_with(s, store).await;
    r.open("C1").await;
    archive(&r).await;
    let cmd = Command::Scheduled;
    refuses(
        &r,
        cmd(ScheduledCommand::Schedule {
            channel: "C1".into(),
            thread_ts: None,
            text: "later".into(),
            post_at: at,
        }),
    )
    .await;
    r.send(Command::OpenView(ViewKind::Scheduled));
    let listed = |v: &ViewState| {
        let s = v.view.as_ref().and_then(|d| d.scheduled());
        s.map_or(0, |s| s.rows.len())
    };
    r.until(|v| listed(v) == 1).await;
    let (channel, id) = ("C1".to_string(), "Qold".to_string());
    refuses(
        &r,
        cmd(ScheduledCommand::SendScheduledNow {
            channel: channel.clone(),
            id: id.clone(),
        }),
    )
    .await;
    refuses(
        &r,
        cmd(ScheduledCommand::Reschedule {
            channel: channel.clone(),
            id: id.clone(),
            post_at: at + 60,
        }),
    )
    .await;
    let v = refuses(
        &r,
        cmd(ScheduledCommand::EditScheduled {
            id: id.clone(),
            doc: Doc::from_mrkdwn("new"),
        }),
    )
    .await;
    let edit = v.view.as_ref().unwrap().scheduled().unwrap().edit.clone();
    assert_eq!(edit.unwrap().outcome, EditOutcome::Failed);
    r.send(cmd(ScheduledCommand::DeleteScheduled { channel, id }));
    r.until(|v| listed(v) == 0).await;
}

/// Where there is no box, the saved drafts are not offered: one opened would go unseen.
#[tokio::test(start_paused = true)]
async fn saved_drafts_are_offered_only_over_a_box() {
    let r = start(Shared::plain()).await;
    r.open("C1").await;
    let swap = SavedDraftCommand::Swap {
        key: "C1".into(),
        text: "kept".into(),
        open: None,
    };
    r.send(Command::Drafts(DraftsCommand::Saved(swap)));
    r.until(|v| v.saved_drafts.contains_key("C1")).await;
    archive(&r).await;
    r.until(|v| !v.saved_drafts.contains_key("C1")).await;
    r.event(Event::ChannelArchived {
        channel: "C1".into(),
        archived: false,
    });
    r.until(|v| v.saved_drafts.contains_key("C1")).await;
}
