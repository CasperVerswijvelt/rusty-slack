//! Channel browsing (`conversations.list`, `join`, `create`), `files.list` and file search.
//! Every field but the id is optional on the wire.

use serde::Deserialize;
use serde_json::Value;

use super::File;
use super::value::{bool_at, count_at, int_at, next_cursor, str_at, strs_at};

/// A channel from `conversations.list`, `join` or `create`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChannelInfo {
    pub id: String,
    pub name: String,
    pub is_private: bool,
    pub is_archived: bool,
    pub is_member: bool,
    pub num_members: Option<u32>,
    /// `None` when empty.
    pub topic: Option<String>,
    pub purpose: Option<String>,
    /// Unix seconds.
    pub created: Option<i64>,
}

impl ChannelInfo {
    fn from_value(v: &Value) -> Option<Self> {
        let nested = |key: &str| v.get(key).and_then(|o| str_at(o, "value"));
        Some(Self {
            id: str_at(v, "id")?,
            name: str_at(v, "name").unwrap_or_default(),
            is_private: bool_at(v, "is_private"),
            is_archived: bool_at(v, "is_archived"),
            is_member: bool_at(v, "is_member"),
            num_members: int_at(v, "num_members").and_then(|n| u32::try_from(n).ok()),
            topic: nested("topic"),
            purpose: nested("purpose"),
            created: int_at(v, "created"),
        })
    }
}

/// `join` and `create` reply `{channel}`.
impl<'de> Deserialize<'de> for ChannelInfo {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let v = Value::deserialize(d)?;
        Self::from_value(v.get("channel").unwrap_or(&v))
            .ok_or_else(|| serde::de::Error::custom("channel without id"))
    }
}

/// Which channels `conversations.list` gives besides the public ones that are not archived.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ChannelListing {
    /// Also private channels: Slack lists only those you are in.
    pub private: bool,
    /// Also archived channels.
    pub archived: bool,
}

/// One page of `conversations.list`. Channels without an id are dropped.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(from = "Value")]
pub struct ChannelsPage {
    pub channels: Vec<ChannelInfo>,
    pub next_cursor: Option<String>,
}

impl From<Value> for ChannelsPage {
    fn from(v: Value) -> Self {
        Self {
            channels: v
                .get("channels")
                .and_then(Value::as_array)
                .map(|a| a.iter().filter_map(ChannelInfo::from_value).collect())
                .unwrap_or_default(),
            next_cursor: next_cursor(&v),
        }
    }
}

/// A file from `files.list` or a file search: the file itself and where it was shared (empty
/// lists from a search, which does not say).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileEntry {
    pub file: File,
    /// The uploader.
    pub user: Option<String>,
    /// Unix seconds.
    pub created: Option<i64>,
    /// Public channels, private channels (`groups`) and DMs (`ims`) it was shared in.
    pub channels: Vec<String>,
    pub groups: Vec<String>,
    pub ims: Vec<String>,
}

/// One page of `files.list`. Files without an id are dropped.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(from = "Value")]
pub struct FilesPage {
    pub files: Vec<FileEntry>,
    pub page: u32,
    pub pages: u32,
    pub total: u32,
}

impl From<Value> for FilesPage {
    fn from(v: Value) -> Self {
        let paging = v.get("paging").unwrap_or(&Value::Null);
        Self {
            files: v
                .get("files")
                .and_then(Value::as_array)
                .map(|a| a.iter().filter_map(file_entry).collect())
                .unwrap_or_default(),
            page: count_at(paging, "page"),
            pages: count_at(paging, "pages"),
            total: count_at(paging, "total"),
        }
    }
}

fn file_entry(v: &Value) -> Option<FileEntry> {
    Some(FileEntry {
        file: File::deserialize(v).ok()?,
        user: str_at(v, "user"),
        created: int_at(v, "created"),
        channels: strs_at(v, "channels"),
        groups: strs_at(v, "groups"),
        ims: strs_at(v, "ims"),
    })
}

/// One page of `search.modules` or `search.files` files. Files without an id are dropped.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FilePage {
    pub files: Vec<FileEntry>,
    /// `None` when Slack did not say.
    pub total: Option<u32>,
    pub page: u32,
    pub has_more: bool,
}

impl FilePage {
    /// Reads the reply for page `page` of `count` files. The `pagination` key names are
    /// inferred (docs/reference/search-modules.md): without a page count, a page of fewer
    /// than `count` items is the last.
    pub(crate) fn read(v: &Value, page: u32, count: u32) -> Self {
        let items = v
            .get("items")
            .and_then(Value::as_array)
            .map_or(&[][..], Vec::as_slice);
        let paging = v.get("pagination").unwrap_or(&Value::Null);
        let num = |key: &str| int_at(paging, key).and_then(|n| u32::try_from(n).ok());
        let more = match num("page_count") {
            Some(pages) => page < pages,
            None => items.len() >= count as usize,
        };
        Self {
            files: items.iter().filter_map(file_entry).collect(),
            total: num("total_count"),
            page,
            has_more: more && !items.is_empty(),
        }
    }

    /// Reads a `search.files` reply (`files.matches`, `files.paging`) for page `page` of
    /// `count` files. Where a file was shared is left out, so rows look as `search.modules`'.
    pub(crate) fn read_files(v: &Value, page: u32, count: u32) -> Self {
        let found = v.get("files").unwrap_or(&Value::Null);
        let items = found
            .get("matches")
            .and_then(Value::as_array)
            .map_or(&[][..], Vec::as_slice);
        let paging = found.get("paging").unwrap_or(&Value::Null);
        let num = |key: &str| int_at(paging, key).and_then(|n| u32::try_from(n).ok());
        let more = match num("pages") {
            Some(pages) => page < pages,
            None => items.len() >= count as usize,
        };
        let shared_nowhere = |f: FileEntry| FileEntry {
            channels: Vec::new(),
            groups: Vec::new(),
            ims: Vec::new(),
            ..f
        };
        Self {
            files: items
                .iter()
                .filter_map(file_entry)
                .map(shared_nowhere)
                .collect(),
            total: num("total"),
            page,
            has_more: more && !items.is_empty(),
        }
    }
}
