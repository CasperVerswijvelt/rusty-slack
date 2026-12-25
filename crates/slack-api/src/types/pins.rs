//! Pins, bookmarks and scheduled messages: small records read leniently.

use serde::Deserialize;
use serde_json::Value;

use super::value::{int_at, next_cursor, str_at};
use super::{Message, RichTextBlock};

/// One pinned message from `pins.list`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PinnedItem {
    /// Unix seconds.
    pub created: Option<i64>,
    pub created_by: Option<String>,
    pub message: Message,
}

impl PinnedItem {
    /// The `type: "message"` items that carry a readable message, in the order Slack sent
    /// them (newest first).
    pub(crate) fn list_from(body: &Value) -> Vec<Self> {
        let items = body.get("items").and_then(Value::as_array);
        items
            .into_iter()
            .flatten()
            .filter(|i| i.get("type").and_then(Value::as_str) == Some("message"))
            .filter_map(|i| {
                Some(Self {
                    created: int_at(i, "created"),
                    created_by: str_at(i, "created_by"),
                    message: Message::deserialize(i.get("message")?).ok()?,
                })
            })
            .collect()
    }
}

/// A channel bookmark. Folder children carry their folder's id in `parent_id`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bookmark {
    pub id: String,
    pub title: String,
    pub link: Option<String>,
    /// `:name:`.
    pub emoji: Option<String>,
    pub icon_url: Option<String>,
    /// `link`, `message`, `file`, `local_folder`, `shortcut`.
    pub kind: String,
    /// Sort key (a string): lower comes first.
    pub rank: String,
    pub parent_id: Option<String>,
}

/// What `bookmarks.edit` sets. A `None` stays as it is on Slack; a folder takes a title only.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BookmarkChange {
    pub title: String,
    pub link: Option<String>,
    /// `:name:`; empty clears it.
    pub emoji: Option<String>,
}

impl Bookmark {
    pub(crate) fn from_value(v: &Value) -> Option<Self> {
        Some(Self {
            id: str_at(v, "id")?,
            title: str_at(v, "title").unwrap_or_default(),
            link: str_at(v, "link"),
            emoji: str_at(v, "emoji"),
            icon_url: str_at(v, "icon_url"),
            kind: str_at(v, "type").unwrap_or_default(),
            rank: str_at(v, "rank").unwrap_or_default(),
            parent_id: str_at(v, "parent_id"),
        })
    }

    /// Entries without an id are left out; the rest in rank order.
    pub(crate) fn list_from(body: &Value) -> Vec<Self> {
        let mut list: Vec<Self> = body
            .get("bookmarks")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Self::from_value)
            .collect();
        list.sort_by(|a, b| a.rank.cmp(&b.rank));
        list
    }
}

/// A message scheduled with `chat.scheduleMessage`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScheduledMessage {
    /// `Q...`.
    pub id: String,
    pub channel: String,
    /// Unix seconds.
    pub post_at: i64,
    pub text: String,
    /// The `rich_text` blocks it holds, when the list or the answer has them.
    pub blocks: Vec<RichTextBlock>,
}

fn blocks_at(v: &Value) -> Vec<RichTextBlock> {
    v.get("blocks")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|b| serde_json::from_value(b.clone()).ok())
        .collect()
}

impl ScheduledMessage {
    /// A `chat.scheduledMessages.list` entry.
    fn from_list_entry(v: &Value) -> Option<Self> {
        Some(Self {
            id: str_at(v, "id")?,
            channel: str_at(v, "channel_id")?,
            post_at: int_at(v, "post_at")?,
            text: str_at(v, "text").unwrap_or_default(),
            blocks: blocks_at(v),
        })
    }

    pub(crate) fn page_from(body: &Value) -> (Vec<Self>, Option<String>) {
        let list = body
            .get("scheduled_messages")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Self::from_list_entry)
            .collect();
        (list, next_cursor(body))
    }

    /// The `chat.scheduleMessage` answer; `text` is what was sent when the answer has none.
    pub(crate) fn from_schedule(
        body: &Value,
        channel: &str,
        post_at: i64,
        text: &str,
    ) -> Option<Self> {
        Some(Self {
            id: str_at(body, "scheduled_message_id")?,
            channel: str_at(body, "channel").unwrap_or_else(|| channel.to_owned()),
            post_at: int_at(body, "post_at").unwrap_or(post_at),
            text: body
                .get("message")
                .and_then(|m| str_at(m, "text"))
                .unwrap_or_else(|| text.to_owned()),
            blocks: body.get("message").map(blocks_at).unwrap_or_default(),
        })
    }
}
