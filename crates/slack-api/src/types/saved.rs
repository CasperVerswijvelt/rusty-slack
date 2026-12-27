//! Saved for later (`saved.*`), web only. Shapes in `docs/reference/slack-web-api.md`;
//! every field but the item's channel and ts is optional on the wire.

use serde_json::Value;

use super::value::{bool_at, int_at, need_str, need_ts, next_cursor, str_at, whole_list};
use crate::decode::{Read, deserialize_by_reading};

deserialize_by_reading!(SavedPage);

/// One saved message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SavedItem {
    /// `item_id`: the channel of the message.
    pub channel: String,
    pub ts: String,
    pub item_type: String,
    /// Unix seconds.
    pub date_created: Option<i64>,
    /// Unix seconds; `None` when no reminder is set (sent as 0).
    pub date_due: Option<i64>,
    /// Unix seconds; `None` while not completed.
    pub date_completed: Option<i64>,
    pub is_archived: bool,
    pub state: Option<String>,
}

impl SavedItem {
    /// `None` when the item has no channel or ts.
    pub(crate) fn from_value(v: &Value) -> Option<Self> {
        Some(Self {
            channel: need_str(v, "item_id")?,
            ts: need_ts(v, "ts")?,
            item_type: str_at(v, "item_type").unwrap_or_else(|| "message".to_owned()),
            date_created: int_at(v, "date_created"),
            date_due: positive(v, "date_due"),
            date_completed: positive(v, "date_completed"),
            is_archived: bool_at(v, "is_archived"),
            state: str_at(v, "state"),
        })
    }

    /// The `{item}` reply to a save Slack accepted, or what was sent when it lacks that.
    pub(crate) fn added(body: &Value, channel: &str, ts: &str, due: Option<i64>) -> Self {
        Self::from_value(body.get("item").unwrap_or(body)).unwrap_or(Self {
            channel: channel.to_owned(),
            ts: ts.to_owned(),
            item_type: "message".to_owned(),
            date_created: None,
            date_due: due.filter(|n| *n > 0),
            date_completed: None,
            is_archived: false,
            state: None,
        })
    }
}

/// One page of `saved.list`. Files, reminders and items without a channel or ts are left out.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SavedPage {
    pub items: Vec<SavedItem>,
    pub next_cursor: Option<String>,
}

impl Read for SavedPage {
    const NEEDS: &'static str = "readable saved items";

    fn read(v: &Value) -> Option<Self> {
        let items = whole_list(v, "saved_items", |i| {
            if str_at(i, "item_type").is_some_and(|t| t != "message") {
                return Some(None);
            }
            SavedItem::from_value(i).map(Some)
        })?;
        Some(Self {
            items: items.into_iter().flatten().collect(),
            next_cursor: next_cursor(v),
        })
    }
}

/// Which items `saved.list` lists.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SavedFilter {
    /// In progress.
    Saved,
    Completed,
    Archived,
}

impl SavedFilter {
    pub(crate) fn param(self) -> &'static str {
        match self {
            Self::Saved => "saved",
            Self::Completed => "completed",
            Self::Archived => "archived",
        }
    }
}

/// What `saved.update` changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SavedUpdate {
    Complete,
    Uncomplete,
    /// A new reminder time (unix seconds), or `None` to clear it.
    Due(Option<i64>),
}

/// A time at `key`; 0 and missing are `None`.
fn positive(v: &Value, key: &str) -> Option<i64> {
    int_at(v, key).filter(|n| *n > 0)
}
