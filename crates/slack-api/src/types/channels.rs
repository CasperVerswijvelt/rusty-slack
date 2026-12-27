//! Channel browsing (`conversations.list`, `join`, `create`), `files.list` and file search.
//! Every field but the id is optional on the wire.

use serde_json::Value;

use super::File;
use super::value::{
    bool_at, count_at, int_at, items, items_at, list_at, list_of, need_obj, need_str, need_ts,
    next_cursor, num_at, str_at, strs_at, ts_at,
};
use crate::decode::{Read, deserialize_by_reading};

deserialize_by_reading!(ChannelInfo, ChannelsPage, FilesPage, FileInfo);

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
            id: need_str(v, "id")?,
            name: str_at(v, "name").unwrap_or_default(),
            is_private: bool_at(v, "is_private"),
            is_archived: bool_at(v, "is_archived"),
            is_member: bool_at(v, "is_member"),
            num_members: num_at(v, "num_members"),
            topic: nested("topic"),
            purpose: nested("purpose"),
            created: int_at(v, "created"),
        })
    }
}

/// `join` and `create` reply `{channel}`.
impl Read for ChannelInfo {
    const NEEDS: &'static str = "channel id";

    fn read(v: &Value) -> Option<Self> {
        Self::from_value(v.get("channel").unwrap_or(v))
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
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ChannelsPage {
    pub channels: Vec<ChannelInfo>,
    pub next_cursor: Option<String>,
}

impl Read for ChannelsPage {
    const NEEDS: &'static str = "object";

    fn read(v: &Value) -> Option<Self> {
        Some(Self {
            channels: items_at(v, "channels", ChannelInfo::from_value),
            next_cursor: next_cursor(v),
        })
    }
}

/// The documented `types` of `files.list` that filter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileTypes {
    Images,
    Pdfs,
    Snippets,
    Zips,
    /// Posts.
    Spaces,
    Gdocs,
}

impl FileTypes {
    pub fn id(self) -> &'static str {
        match self {
            Self::Images => "images",
            Self::Pdfs => "pdfs",
            Self::Snippets => "snippets",
            Self::Zips => "zips",
            Self::Spaces => "spaces",
            Self::Gdocs => "gdocs",
        }
    }
}

/// What to ask `files.list` for. Only what is set is sent.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FilesQuery {
    pub channel: Option<String>,
    pub user: Option<String>,
    pub types: Option<FileTypes>,
    /// From 1; 0 is unset.
    pub page: u32,
    /// Files per page; 0 is unset.
    pub count: u32,
}

/// One message a file was shared in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileShare {
    pub channel: String,
    pub ts: String,
    /// The thread, when the message is in one.
    pub thread_ts: Option<String>,
}

/// A file from `files.list`, `files.info` or a file search: the file itself and where it was
/// shared (empty where the reply does not say).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileEntry {
    pub file: File,
    /// The uploader.
    pub user: Option<String>,
    /// Unix seconds.
    pub created: Option<i64>,
    /// The messages it was shared in, public ones first.
    pub shares: Vec<FileShare>,
    /// Public channels, private channels (`groups`) and DMs (`ims`) it was shared in.
    pub channels: Vec<String>,
    pub groups: Vec<String>,
    pub ims: Vec<String>,
}

/// One page of `files.list`. Files without an id are dropped.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FilesPage {
    pub files: Vec<FileEntry>,
    pub page: u32,
    pub pages: u32,
    pub total: u32,
}

impl Read for FilesPage {
    const NEEDS: &'static str = "object";

    fn read(v: &Value) -> Option<Self> {
        let paging = v.get("paging").unwrap_or(&Value::Null);
        Some(Self {
            files: items_at(v, "files", file_entry),
            page: count_at(paging, "page"),
            pages: count_at(paging, "pages"),
            total: count_at(paging, "total"),
        })
    }
}

fn file_entry(v: &Value) -> Option<FileEntry> {
    Some(FileEntry {
        file: File::read(v)?,
        user: str_at(v, "user"),
        created: int_at(v, "created"),
        shares: shares(v),
        channels: strs_at(v, "channels"),
        groups: strs_at(v, "groups"),
        ims: strs_at(v, "ims"),
    })
}

/// `shares.public` and `shares.private`: per channel id a list of `{ts, thread_ts?}`.
fn shares(v: &Value) -> Vec<FileShare> {
    let of = |kind: &str| v.get("shares")?.get(kind)?.as_object();
    ["public", "private"]
        .into_iter()
        .filter_map(of)
        .flatten()
        .flat_map(|(channel, list)| {
            items(list_of(list).unwrap_or_default(), "shares", |s| {
                Some(FileShare {
                    channel: channel.clone(),
                    ts: need_ts(s, "ts")?,
                    thread_ts: ts_at(s, "thread_ts"),
                })
            })
        })
        .collect()
}

/// The `{file}` reply of `files.info`.
pub(crate) struct FileInfo(pub FileEntry);

impl Read for FileInfo {
    const NEEDS: &'static str = "file id";

    fn read(v: &Value) -> Option<Self> {
        let file = need_obj(v, "file")?;
        file_entry(file).map(FileInfo)
    }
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
        let found = list_at(v, "items");
        let paging = v.get("pagination").unwrap_or(&Value::Null);
        let num = |key: &str| num_at::<u32>(paging, key);
        let more = match num("page_count") {
            Some(pages) => page < pages,
            None => found.len() >= count as usize,
        };
        Self {
            total: num("total_count"),
            page,
            has_more: more && !found.is_empty(),
            files: items(found, "files", file_entry),
        }
    }

    /// Reads a `search.files` reply (`files.matches`, `files.paging`) for page `page` of
    /// `count` files.
    pub(crate) fn read_files(v: &Value, page: u32, count: u32) -> Self {
        let files = v.get("files").unwrap_or(&Value::Null);
        let found = list_at(files, "matches");
        let paging = files.get("paging").unwrap_or(&Value::Null);
        let num = |key: &str| num_at::<u32>(paging, key);
        let more = match num("pages") {
            Some(pages) => page < pages,
            None => found.len() >= count as usize,
        };
        Self {
            total: num("total"),
            page,
            has_more: more && !found.is_empty(),
            files: items(found, "files", file_entry),
        }
    }
}
