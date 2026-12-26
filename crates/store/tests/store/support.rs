//! Shared helpers for the suite.

use slack_store::*;

pub(crate) fn msg(ts: &str, text: &str) -> MessageRecord {
    MessageRecord {
        root: None,
        channel: "C1".into(),
        ts: ts.into(),
        user: Some("U1".into()),
        text: text.into(),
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
        rich_text: Vec::new(),
    }
}

pub(crate) fn texts(s: &Store, channel: &str) -> Vec<String> {
    s.latest_messages(channel, 100)
        .unwrap()
        .into_iter()
        .map(|m| m.text)
        .collect()
}

pub(crate) fn reply(ts: &str, parent: &str, text: &str) -> MessageRecord {
    let mut m = msg(ts, text);
    m.thread_ts = Some(parent.into());
    m
}

pub(crate) fn parent(ts: &str, text: &str) -> MessageRecord {
    let mut m = msg(ts, text);
    m.thread_ts = Some(ts.into());
    m.reply_count = 2;
    m.latest_reply = Some("400.000001".into());
    m
}

pub(crate) fn section(
    id: &str,
    kind: &str,
    next: Option<&str>,
    channels: &[&str],
) -> SectionRecord {
    SectionRecord {
        id: id.into(),
        name: format!("name {id}"),
        emoji: format!("e{id}"),
        kind: kind.into(),
        next_id: next.map(Into::into),
        channel_ids: channels.iter().map(|c| c.to_string()).collect(),
    }
}
