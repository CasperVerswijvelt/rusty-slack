//! Sidebar sections from the web-only `users.channelSections.list`. Shapes in
//! `docs/reference/slack-web-api.md`; every field is optional on the wire.

use serde_json::Value;

use super::value::{bool_at, int_at, need_str, num_at, str_at, strs_at, whole_list};
use crate::decode::{Read, deserialize_by_reading};

deserialize_by_reading!(StarsPage, SectionsPage);

/// A section's `type`. Unknown types are kept as [`SectionKind::Other`].
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum SectionKind {
    /// A section the user made (`standard`).
    Standard,
    /// The built-in Channels section.
    Channels,
    /// The built-in Direct messages section.
    DirectMessages,
    /// Starred.
    Stars,
    Other(String),
}

impl SectionKind {
    pub fn parse(s: &str) -> Self {
        match s {
            "standard" => Self::Standard,
            "channels" => Self::Channels,
            "direct_messages" => Self::DirectMessages,
            "stars" => Self::Stars,
            other => Self::Other(other.to_owned()),
        }
    }

    /// The wire name; [`Self::parse`] reads it back.
    pub fn as_str(&self) -> &str {
        match self {
            Self::Standard => "standard",
            Self::Channels => "channels",
            Self::DirectMessages => "direct_messages",
            Self::Stars => "stars",
            Self::Other(s) => s,
        }
    }
}

/// One sidebar section. Order is a linked list through `next_id`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChannelSection {
    /// `channel_section_id`, such as `L0123`.
    pub id: String,
    /// Empty for built-in sections.
    pub name: String,
    /// `Standard` when the wire omits the type.
    pub kind: SectionKind,
    /// Bare emoji name, empty for none.
    pub emoji: String,
    /// The next section; `None` on the tail.
    pub next_id: Option<String>,
    /// Unix seconds.
    pub last_updated: Option<i64>,
    pub is_redacted: bool,
    /// `channel_ids_page.channel_ids`: the first page only (no method pages further).
    pub channel_ids: Vec<String>,
}

impl ChannelSection {
    /// `None` without an id.
    pub(crate) fn from_value(v: &Value) -> Option<Self> {
        Some(Self {
            id: need_str(v, "channel_section_id")?,
            name: str_at(v, "name").unwrap_or_default(),
            kind: str_at(v, "type").map_or(SectionKind::Standard, |t| SectionKind::parse(&t)),
            emoji: str_at(v, "emoji").unwrap_or_default(),
            next_id: str_at(v, "next_channel_section_id"),
            last_updated: int_at(v, "last_updated"),
            is_redacted: bool_at(v, "is_redacted"),
            channel_ids: v
                .get("channel_ids_page")
                .map(|p| strs_at(p, "channel_ids"))
                .unwrap_or_default(),
        })
    }
}

/// One page of `stars.list`: the ids of its starred conversations. The list also holds
/// starred messages and files, which are left out.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StarsPage {
    pub channels: Vec<String>,
    /// The next `page` to ask for; `None` on the last page.
    pub next_page: Option<u32>,
}

impl Read for StarsPage {
    const NEEDS: &'static str = "readable stars";

    fn read(v: &Value) -> Option<Self> {
        let starred = |i: &Value| {
            Some(match need_str(i, "type")?.as_str() {
                "channel" | "im" | "group" => Some(need_str(i, "channel")?),
                _ => None,
            })
        };
        let paging = v.get("paging").unwrap_or(&Value::Null);
        let page: Option<u32> = num_at(paging, "page");
        let pages = num_at(paging, "pages");
        Some(Self {
            channels: (whole_list(v, "items", starred)?.into_iter())
                .flatten()
                .collect(),
            next_page: page.filter(|p| pages > Some(*p)).map(|p| p + 1),
        })
    }
}

/// One page of `users.channelSections.list`. Sections without an id are dropped.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SectionsPage {
    pub sections: Vec<ChannelSection>,
    /// The top-level `cursor`; `None` when empty (the last page).
    pub next_cursor: Option<String>,
}

impl Read for SectionsPage {
    const NEEDS: &'static str = "readable sections";

    fn read(v: &Value) -> Option<Self> {
        Some(Self {
            sections: whole_list(v, "channel_sections", ChannelSection::from_value)?,
            next_cursor: str_at(v, "cursor"),
        })
    }
}
