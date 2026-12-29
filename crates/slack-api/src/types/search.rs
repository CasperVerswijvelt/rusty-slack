//! `search.messages`.

use serde_json::Value;
use url::Url;

use super::boot::conversation_name;
use super::value::{bool_at, items_at, list_at, need_obj, need_str, need_ts, num_at, str_at};
use super::words::words_of_message;
use crate::decode::{Read, deserialize_by_reading};

deserialize_by_reading!(SearchPage);

/// The order of message and file results.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum SearchSort {
    #[default]
    Relevant,
    Newest,
    Oldest,
}

impl SearchSort {
    pub const ALL: [SearchSort; 3] = [Self::Relevant, Self::Newest, Self::Oldest];

    pub fn label(self) -> &'static str {
        match self {
            Self::Relevant => "Most relevant",
            Self::Newest => "Newest",
            Self::Oldest => "Oldest",
        }
    }

    /// The `sort` and `sort_dir` parameters.
    pub(crate) fn params(self) -> (&'static str, &'static str) {
        match self {
            Self::Relevant => ("score", "desc"),
            Self::Newest => ("timestamp", "desc"),
            Self::Oldest => ("timestamp", "asc"),
        }
    }
}

/// One page of `search.messages` results. Pages count from 1.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SearchPage {
    pub total: u32,
    pub page: u32,
    pub pages: u32,
    pub matches: Vec<SearchMatch>,
}

/// One `search.messages` match. Matches without a channel id or ts are dropped.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchMatch {
    pub ts: String,
    pub channel_id: String,
    /// Channel name; a DM's is the peer's user id.
    pub channel_name: Option<String>,
    pub is_im: bool,
    pub is_mpim: bool,
    pub user: Option<String>,
    pub username: Option<String>,
    /// Raw mrkdwn with U+E000 and U+E001 around each highlighted term.
    pub text: String,
    /// The thread of a reply, from the permalink's `thread_ts` query parameter.
    pub thread_ts: Option<String>,
    /// The name of each attached file.
    pub files: Vec<String>,
    /// A `/me` message.
    pub me: bool,
}

impl Read for SearchPage {
    const NEEDS: &'static str = "object";

    fn read(v: &Value) -> Option<Self> {
        let found = v.get("messages").unwrap_or(&Value::Null);
        let part = |key: &str| found.get(key).unwrap_or(&Value::Null);
        let (paging, pagination) = (part("paging"), part("pagination"));
        let num = |in_paging: &str, in_pagination: &str| {
            num_at(paging, in_paging).or_else(|| num_at(pagination, in_pagination))
        };
        Some(Self {
            total: num("total", "total_count")
                .or_else(|| num_at(found, "total"))
                .unwrap_or(0),
            page: num("page", "page").unwrap_or(1),
            pages: num("pages", "page_count").unwrap_or(0),
            matches: items_at(found, "matches", SearchMatch::read),
        })
    }
}

impl SearchMatch {
    fn read(v: &Value) -> Option<Self> {
        let channel = need_obj(v, "channel")?;
        let thread_of = |link: String| {
            let url = Url::parse(&link).ok()?;
            let (_, ts) = url.query_pairs().find(|(k, _)| k == "thread_ts")?;
            Some(ts.into_owned()).filter(|ts| !ts.is_empty())
        };
        let name = |f: &Value| str_at(f, "name").or_else(|| str_at(f, "title"));
        Some(Self {
            ts: need_ts(v, "ts")?,
            channel_id: need_str(channel, "id")?,
            channel_name: Some(conversation_name(channel, bool_at(channel, "is_mpim")))
                .filter(|name| !name.is_empty()),
            is_im: bool_at(channel, "is_im"),
            is_mpim: bool_at(channel, "is_mpim"),
            files: list_at(v, "files").into_iter().filter_map(name).collect(),
            me: str_at(v, "subtype").as_deref() == Some("me_message"),
            user: str_at(v, "user"),
            username: str_at(v, "username"),
            text: str_at(v, "text")
                .or_else(|| words_of_message(v))
                .unwrap_or_default(),
            thread_ts: str_at(v, "permalink").and_then(thread_of),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_named_group_dm_match_has_its_name() {
        let v = serde_json::json!({
            "ts": "1700000000.000100",
            "text": "hi",
            "channel": {
                "id": "G1", "is_mpim": true, "name": "mpdm-a--b-1",
                "properties": { "name": "Crew" },
            },
        });
        let found = SearchMatch::read(&v).unwrap();
        assert_eq!(found.channel_name.as_deref(), Some("Crew"));
    }
}
