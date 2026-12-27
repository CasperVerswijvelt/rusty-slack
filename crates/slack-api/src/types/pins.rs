//! Pins, bookmarks and scheduled messages: small records.

use serde_json::Value;

use super::rich_text::parse_rich_text;
use super::value::{int_at, list_at, need_str, needed, next_cursor, str_at, text_at, whole_list};
use super::{Message, RichTextBlock};
use crate::decode::Read;

/// One pinned message from `pins.list`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PinnedItem {
    /// Unix seconds.
    pub created: Option<i64>,
    pub created_by: Option<String>,
    pub message: Message,
}

impl PinnedItem {
    /// The items with a message, in the order Slack sent them (newest first). Files are left
    /// out. `None` for a list that cannot be read.
    pub(crate) fn list_from(body: &Value) -> Option<Vec<Self>> {
        let pins = whole_list(body, "items", |i| {
            let Some(message) = i.get("message").filter(|m| m.is_object()) else {
                let file = str_at(i, "type").filter(|t| t != "message");
                return needed(i, "message", "an object", file.map(|_| None));
            };
            Some(Some(Self {
                created: int_at(i, "created"),
                created_by: str_at(i, "created_by"),
                message: Message::read(message)?,
            }))
        })?;
        Some(pins.into_iter().flatten().collect())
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
            id: need_str(v, "id")?,
            title: str_at(v, "title").unwrap_or_default(),
            link: str_at(v, "link"),
            emoji: str_at(v, "emoji"),
            icon_url: str_at(v, "icon_url"),
            kind: str_at(v, "type").unwrap_or_default(),
            rank: str_at(v, "rank").unwrap_or_default(),
            parent_id: str_at(v, "parent_id"),
        })
    }

    /// Entries without an id are left out; the rest in rank order. `None` for a list that
    /// cannot be read.
    pub(crate) fn list_from(body: &Value) -> Option<Vec<Self>> {
        let mut list = whole_list(body, "bookmarks", Self::from_value)?;
        list.sort_by(|a, b| a.rank.cmp(&b.rank));
        Some(list)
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
    parse_rich_text(&list_at(v, "blocks"))
}

/// The id of a scheduled message; Slack's documentation shows a number.
fn id_at(v: &Value, key: &'static str) -> Option<String> {
    needed(v, key, "an id", text_at(v, key))
}

impl ScheduledMessage {
    /// A `chat.scheduledMessages.list` entry.
    fn from_list_entry(v: &Value) -> Option<Self> {
        Some(Self {
            id: id_at(v, "id")?,
            channel: need_str(v, "channel_id")?,
            // Shown at a made-up time it could be sent by surprise.
            post_at: needed(v, "post_at", "a time", int_at(v, "post_at"))?,
            text: str_at(v, "text").unwrap_or_default(),
            blocks: blocks_at(v),
        })
    }

    /// A page and the cursor of the next. `None` for a list that cannot be read.
    pub(crate) fn page_from(body: &Value) -> Option<(Vec<Self>, Option<String>)> {
        let list = whole_list(body, "scheduled_messages", Self::from_list_entry)?;
        Some((list, next_cursor(body)))
    }

    /// The `chat.scheduleMessage` answer; `text` is what was sent when the answer has none. The
    /// id is empty when Slack took the message but did not name it: the list has it.
    pub(crate) fn from_schedule(body: &Value, channel: &str, post_at: i64, text: &str) -> Self {
        Self {
            id: id_at(body, "scheduled_message_id").unwrap_or_default(),
            channel: str_at(body, "channel").unwrap_or_else(|| channel.to_owned()),
            post_at: int_at(body, "post_at").unwrap_or(post_at),
            text: body
                .get("message")
                .and_then(|m| str_at(m, "text"))
                .unwrap_or_else(|| text.to_owned()),
            blocks: body.get("message").map(blocks_at).unwrap_or_default(),
        }
    }
}
