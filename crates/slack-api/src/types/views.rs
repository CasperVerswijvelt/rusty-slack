//! Threads view (`subscriptions.thread.getView`) and activity feed (`activity.feed`), both
//! web only. Shapes in `docs/reference/slack-web-api.md`; every field is optional on the wire.

use serde::Serialize;
use serde_json::Value;

use super::Message;
use super::value::{
    bool_at, count_at, items, items_at, list_of, need_obj, need_str, needed, next_cursor, str_at,
    time_at, ts_at, whole_list,
};
use crate::decode::{Read, deserialize_by_reading};

deserialize_by_reading!(ThreadsView, ActivityPage);

/// One page of followed threads.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ThreadsView {
    /// Threads whose root has no channel or ts are dropped.
    pub threads: Vec<ThreadSummary>,
    pub has_more: bool,
    pub max_ts: Option<String>,
    pub total_unread_replies: u32,
    pub new_threads_count: u32,
}

/// A followed thread: its root and a few replies.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThreadSummary {
    pub channel: String,
    /// Carries `thread_ts`, `reply_count` and `latest_reply`.
    pub root: Message,
    /// The thread's read cursor.
    pub last_read: Option<String>,
    pub subscribed: bool,
    /// Newest replies, oldest first.
    pub latest_replies: Vec<Message>,
    /// `None` when the key is absent (or null), as in real `getView` threads: derive the count
    /// from `latest_replies` and `last_read`.
    pub unread_replies: Option<Vec<Message>>,
}

impl Read for ThreadsView {
    const NEEDS: &'static str = "readable threads";

    fn read(v: &Value) -> Option<Self> {
        Some(Self {
            threads: whole_list(v, "threads", ThreadSummary::read)?,
            has_more: bool_at(v, "has_more"),
            max_ts: ts_at(v, "max_ts"),
            total_unread_replies: count_at(v, "total_unread_replies"),
            new_threads_count: count_at(v, "new_threads_count"),
        })
    }
}

impl ThreadSummary {
    fn read(v: &Value) -> Option<Self> {
        let root = need_obj(v, "root_msg")?;
        let unread = v.get("unread_replies").and_then(list_of);
        Some(Self {
            channel: need_str(root, "channel")?,
            root: Message::read(root)?,
            last_read: ts_at(root, "last_read"),
            subscribed: bool_at(root, "subscribed"),
            latest_replies: items_at(v, "latest_replies", Message::read),
            unread_replies: unread.map(|list| items(list, "unread_replies", Message::read)),
        })
    }
}

/// What an activity item is about, from `item.type`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ActivityKind {
    /// `at_user`, `at_user_group`, `at_channel`, `at_everyone`, `keyword`.
    Mention,
    /// `thread_v2`.
    Thread,
    /// `message_reaction`.
    Reaction,
    Other(String),
}

impl ActivityKind {
    pub fn parse(item_type: &str) -> Self {
        match item_type {
            "at_user" | "at_user_group" | "at_channel" | "at_everyone" | "keyword" => Self::Mention,
            "thread_v2" => Self::Thread,
            "message_reaction" => Self::Reaction,
            other => Self::Other(other.to_owned()),
        }
    }
}

/// One activity feed item. The message body is not in the feed: fetch it with
/// `messages_list`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActivityItem {
    pub key: String,
    /// Kept as sent (a ts string, or a number as text): the mark calls echo it.
    pub feed_ts: String,
    pub is_unread: bool,
    /// The raw `item.type`.
    pub item_type: String,
    pub kind: ActivityKind,
    pub channel: Option<String>,
    /// The message: for a thread item its latest reply.
    pub ts: Option<String>,
    pub thread_ts: Option<String>,
    /// The message's author.
    pub author: Option<String>,
    /// Reaction emoji name, for a reaction item.
    pub reaction: Option<String>,
    /// Who reacted, for a reaction item.
    pub reactor: Option<String>,
    /// Unread replies, for a thread item.
    pub unread_replies: u32,
}

impl ActivityItem {
    /// The entry that marks this item read or unread.
    pub fn entry(&self) -> ActivityEntry {
        ActivityEntry {
            item_type: self.item_type.clone(),
            key: self.key.clone(),
            feed_ts: self.feed_ts.clone(),
        }
    }

    /// `None` without a key, a feed ts or an item type (the mark calls need all three).
    fn from_value(v: &Value) -> Option<Self> {
        let item = need_obj(v, "item")?;
        let item_type = need_str(item, "type")?;
        let message = item.get("message").unwrap_or(&Value::Null);
        let thread = item
            .pointer("/bundle_info/payload/thread_entry")
            .unwrap_or(&Value::Null);
        let reaction = item.get("reaction").unwrap_or(&Value::Null);
        Some(Self {
            key: need_str(v, "key")?,
            feed_ts: needed(v, "feed_ts", "a ts", time_at(v, "feed_ts"))?,
            is_unread: bool_at(v, "is_unread"),
            kind: ActivityKind::parse(&item_type),
            item_type,
            channel: str_at(message, "channel").or_else(|| str_at(thread, "channel_id")),
            ts: ts_at(message, "ts").or_else(|| ts_at(thread, "latest_ts")),
            thread_ts: ts_at(message, "thread_ts").or_else(|| ts_at(thread, "thread_ts")),
            author: str_at(message, "author_user_id"),
            reaction: str_at(reaction, "name"),
            reactor: str_at(reaction, "user"),
            unread_replies: count_at(thread, "unread_msg_count"),
        })
    }
}

/// One `entries` element of `activity.markRead` and `activity.markUnread`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize)]
pub struct ActivityEntry {
    #[serde(rename = "type")]
    pub item_type: String,
    pub key: String,
    pub feed_ts: String,
}

/// One page of `activity.feed`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ActivityPage {
    pub items: Vec<ActivityItem>,
    pub next_cursor: Option<String>,
}

impl Read for ActivityPage {
    const NEEDS: &'static str = "readable activity";

    fn read(v: &Value) -> Option<Self> {
        Some(Self {
            items: whole_list(v, "items", ActivityItem::from_value)?,
            next_cursor: next_cursor(v),
        })
    }
}
