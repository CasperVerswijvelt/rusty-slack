//! Saved for later (`saved.*`), web only. Shapes in `docs/reference/slack-web-api.md`;
//! every field but the item's channel and ts is optional on the wire.

use serde::Deserialize;
use serde_json::Value;

use super::value::{bool_at, int_at, next_cursor, str_at, ts_at};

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
            channel: str_at(v, "item_id")?,
            ts: ts_at(v, "ts")?,
            item_type: str_at(v, "item_type").unwrap_or_else(|| "message".to_owned()),
            date_created: int_at(v, "date_created"),
            date_due: positive(v, "date_due"),
            date_completed: positive(v, "date_completed"),
            is_archived: bool_at(v, "is_archived"),
            state: str_at(v, "state"),
        })
    }
}

/// `saved.add` and `saved.update` reply `{item}`.
impl<'de> Deserialize<'de> for SavedItem {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let v = Value::deserialize(d)?;
        Self::from_value(v.get("item").unwrap_or(&v))
            .ok_or_else(|| serde::de::Error::custom("saved item without channel or ts"))
    }
}

/// One page of `saved.list`. Items without a channel or ts are dropped.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(from = "Value")]
pub struct SavedPage {
    pub items: Vec<SavedItem>,
    pub next_cursor: Option<String>,
}

impl From<Value> for SavedPage {
    fn from(v: Value) -> Self {
        Self {
            items: v
                .get("saved_items")
                .and_then(Value::as_array)
                .map(|a| a.iter().filter_map(SavedItem::from_value).collect())
                .unwrap_or_default(),
            next_cursor: next_cursor(&v),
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

/// The item a `saved_*` gateway event names. Slack's shape is unconfirmed, so every field
/// may be missing and the fields may sit at the top level or inside `item`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SavedRef {
    pub channel: Option<String>,
    pub ts: Option<String>,
    pub date_due: Option<i64>,
    pub date_completed: Option<i64>,
}

impl SavedRef {
    pub(crate) fn from_event(v: &Value) -> Self {
        let item = v.get("item").filter(|i| i.is_object()).unwrap_or(v);
        Self {
            channel: str_at(item, "item_id"),
            ts: ts_at(item, "ts"),
            date_due: positive(item, "date_due"),
            date_completed: positive(item, "date_completed"),
        }
    }
}

/// A time at `key`; 0 and missing are `None`.
fn positive(v: &Value, key: &str) -> Option<i64> {
    int_at(v, key).filter(|n| *n > 0)
}
