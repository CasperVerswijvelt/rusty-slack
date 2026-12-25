//! `search.messages`.

use serde::Deserialize;
use url::Url;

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
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(from = "RawSearch")]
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
}

#[derive(Deserialize)]
struct RawSearch {
    #[serde(default)]
    messages: serde_json::Value,
}

impl From<RawSearch> for SearchPage {
    fn from(raw: RawSearch) -> Self {
        use serde_json::Value;
        let m = &raw.messages;
        let num = |v: &Value| v.as_u64().and_then(|n| u32::try_from(n).ok());
        let (paging, pagination) = (&m["paging"], &m["pagination"]);
        let total = num(&paging["total"])
            .or_else(|| num(&pagination["total_count"]))
            .or_else(|| num(&m["total"]))
            .unwrap_or(0);
        let page = num(&paging["page"])
            .or_else(|| num(&pagination["page"]))
            .unwrap_or(1);
        let pages = num(&paging["pages"])
            .or_else(|| num(&pagination["page_count"]))
            .unwrap_or(0);
        let matches = m["matches"]
            .as_array()
            .map(|a| a.iter().filter_map(search_match).collect())
            .unwrap_or_default();
        Self {
            total,
            page,
            pages,
            matches,
        }
    }
}

fn search_match(v: &serde_json::Value) -> Option<SearchMatch> {
    let text_at = |v: &serde_json::Value, key: &str| {
        v.get(key)
            .and_then(serde_json::Value::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
    };
    let flag = |key: &str| v["channel"][key].as_bool() == Some(true);
    Some(SearchMatch {
        ts: text_at(v, "ts")?,
        channel_id: text_at(&v["channel"], "id")?,
        channel_name: text_at(&v["channel"], "name"),
        is_im: flag("is_im"),
        is_mpim: flag("is_mpim"),
        files: v["files"]
            .as_array()
            .map(|a| {
                let name = |f| text_at(f, "name").or_else(|| text_at(f, "title"));
                a.iter().filter_map(name).collect()
            })
            .unwrap_or_default(),
        user: text_at(v, "user"),
        username: text_at(v, "username"),
        text: text_at(v, "text").unwrap_or_default(),
        thread_ts: text_at(v, "permalink")
            .and_then(|link| Url::parse(&link).ok())
            .and_then(|url| {
                url.query_pairs()
                    .find(|(k, _)| k == "thread_ts")
                    .map(|(_, v)| v.into_owned())
            })
            .filter(|ts| !ts.is_empty()),
    })
}
