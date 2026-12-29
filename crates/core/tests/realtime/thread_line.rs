//! The line of a reply also sent to the channel: its thread's parent, from the message's
//! `root`, the loaded parent or the cache.

use crate::realtime_support::*;
use slack_api::{File, Root};
use slack_store::{MessageRecord, Store};

const ROOT: &str = "1700000100.000100";
const REPLY: &str = "1700000200.000100";

/// The reply as also sent to the channel.
fn broadcast(root: Option<&str>) -> Message {
    Message {
        subtype: Some("thread_broadcast".into()),
        root: root.map(|text| Root {
            blocks: Vec::new(),
            rich_text: Vec::new(),
            ts: ROOT.into(),
            text: text.into(),
            files: Vec::new(),
            me_by: None,
        }),
        ..reply(REPLY, ROOT, "U2", "shipped")
    }
}

fn parent(text: &str) -> Message {
    Message {
        thread_ts: Some(ROOT.into()),
        reply_count: 1,
        ..msg(ROOT, "U1", text)
    }
}

/// C1 open on `messages`, newest first, on `store`.
async fn open_on(store: Store, messages: Vec<Message>) -> Run {
    let (f, gw) = fake();
    let rows = messages.len();
    f.history.lock().unwrap().insert(
        "C1".into(),
        HistoryPage {
            messages,
            ..empty_page()
        },
    );
    let r = start_on(store, f, gw).await;
    r.open("C1", rows).await;
    r
}

async fn open(messages: Vec<Message>) -> Run {
    open_on(store_with_workspace(), messages).await
}

fn line(v: &ViewState) -> Option<&str> {
    let row = v.messages.iter().find(|m| m.ts == REPLY)?;
    row.root_preview.as_deref()
}

async fn until_line(r: &Run, want: Option<&str>) {
    r.until(|v| v.messages.iter().any(|m| m.ts == REPLY) && line(v) == want)
        .await;
}

#[tokio::test(start_paused = true)]
async fn the_line_reads_the_root_the_reply_carries() {
    let r = open(vec![broadcast(Some("ship *it*\n<@U1> :tada:"))]).await;
    r.until(|v| line(v).is_some_and(|l| l.starts_with("ship it @") && !l.contains('<')))
        .await;
}

#[tokio::test(start_paused = true)]
async fn without_a_root_or_a_parent_the_line_is_bare() {
    let r = open(vec![broadcast(None)]).await;
    r.settle().await;
    until_line(&r, None).await;
}

#[tokio::test(start_paused = true)]
async fn a_loaded_parent_gives_the_line_and_its_edit_and_delete_change_it() {
    let r = open(vec![broadcast(None), parent("ready?")]).await;
    until_line(&r, Some("ready?")).await;
    r.event(Event::MessageChanged {
        channel: "C1".into(),
        message: parent("ready now?"),
    });
    until_line(&r, Some("ready now?")).await;
    r.event(Event::MessageDeleted {
        channel: "C1".into(),
        ts: ROOT.into(),
    });
    until_line(&r, None).await;
}

#[tokio::test(start_paused = true)]
async fn a_tombstoned_parent_leaves_the_bare_line() {
    let r = open(vec![broadcast(Some("ready?")), parent("ready?")]).await;
    r.event(Event::MessageChanged {
        channel: "C1".into(),
        message: Message {
            subtype: Some("tombstone".into()),
            ..parent("This message was deleted.")
        },
    });
    until_line(&r, None).await;
}

#[tokio::test(start_paused = true)]
async fn a_parent_only_the_cache_has_gives_the_line() {
    let store = store_with_workspace();
    let mut cached = MessageRecord {
        channel: "C1".into(),
        ts: ROOT.into(),
        user: Some("U1".into()),
        text: String::new(),
        edited: false,
        reply_count: 1,
        subtype: None,
        author_name: None,
        bot_id: None,
        app_id: None,
        bot: None,
        // A reply of another thread: not in the channel's list.
        thread_ts: Some("1600000000.000100".into()),
        latest_reply: None,
        reply_users: Vec::new(),
        reactions: Vec::new(),
        files: Vec::new(),
        files_deleted: false,
        attachments: Vec::new(),
        blocks: Vec::new(),
        pinned_to: Vec::new(),
        rich_text: Vec::new(),
        root: None,
    };
    cached.files = vec![slack_store::FileRecord {
        id: "F1".into(),
        name: Some("plan.pdf".into()),
        ..Default::default()
    }];
    store.put_messages("C1", &[cached]).unwrap();
    let r = open_on(store, vec![broadcast(None)]).await;
    until_line(&r, Some("plan.pdf")).await;
}

#[tokio::test(start_paused = true)]
async fn a_parent_of_files_only_names_them_on_one_line() {
    let mut files = parent("");
    let named = |name: &str| File {
        id: "F1".into(),
        name: Some(name.into()),
        ..File::default()
    };
    files.files = Some(vec![named("road\nmap.pdf"), named(" ")]);
    let r = open(vec![files, broadcast(None)]).await;
    until_line(&r, Some("road map.pdf")).await;
}

#[tokio::test(start_paused = true)]
async fn a_reply_sent_to_the_channel_by_an_edit_joins_it_once() {
    let r = open(vec![parent("ready?")]).await;
    r.event(new_message("C1", reply(REPLY, ROOT, "U2", "shipped")));
    r.until(|v| v.messages[0].reply_count == 2).await;
    for _ in 0..2 {
        r.event(Event::MessageChanged {
            channel: "C1".into(),
            message: broadcast(Some("ready?")),
        });
    }
    // Not loaded as a thread: Slack's event alone carries it.
    r.until(|v| v.messages.len() == 2).await;
    r.settle().await;
    let v = r.until(|v| line(v) == Some("ready?")).await;
    assert_eq!(v.messages.len(), 2, "{:?}", texts(&v.messages));
}

#[tokio::test(start_paused = true)]
async fn the_sender_of_a_me_parent_is_looked_up() {
    let mut reply = broadcast(Some("waves"));
    reply.root.as_mut().unwrap().me_by = Some("U9".into());
    let r = open(vec![reply]).await;
    until_line(&r, Some("Peer U9 waves")).await;
}
