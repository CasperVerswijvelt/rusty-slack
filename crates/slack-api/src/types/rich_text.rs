//! `rich_text` blocks: what Slack's composer sends and what messages carry. Field names and
//! which fields are always written follow the web client (docs reference, "Sending rich
//! text"). An element this client cannot read is kept as `Other` and written back unchanged.
//! Read-only style flags Slack adds (`highlight`, `client_highlight`, `unlink`) are dropped.

use serde::Serialize;
use serde_json::Value;

use super::value::{bool_at, count_at, list_of, num_at, raw_str_at, str_at};
use crate::decode::{Read, deserialize_by_reading};

deserialize_by_reading!(RichTextBlock, RichTextElement, RichTextInline);

/// One `rich_text` block. `block_id` is left out when `None` (command arguments have none).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "type", rename = "rich_text")]
pub struct RichTextBlock {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub block_id: Option<String>,
    pub elements: Vec<RichTextElement>,
}

impl RichTextBlock {
    /// Whether the block holds nothing but whitespace text.
    pub fn is_blank(&self) -> bool {
        self.elements.iter().all(RichTextElement::is_blank)
    }
}

/// A top-level element of a `rich_text` block.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "type")]
pub enum RichTextElement {
    #[serde(rename = "rich_text_section")]
    Section { elements: Vec<RichTextInline> },
    /// Items are sections. `indent` 0 is the base level; `offset` resumes ordered numbering
    /// after a nested list; `border` 1 is a list inside a quote.
    #[serde(rename = "rich_text_list")]
    List {
        style: ListStyle,
        indent: u32,
        #[serde(skip_serializing_if = "is_zero")]
        offset: u32,
        border: u8,
        elements: Vec<RichTextElement>,
    },
    #[serde(rename = "rich_text_quote")]
    Quote { elements: Vec<RichTextInline> },
    /// A code block: text elements only. `border` 1 is a code block inside a quote.
    #[serde(rename = "rich_text_preformatted")]
    Preformatted {
        elements: Vec<RichTextInline>,
        border: u8,
        /// The syntax name of the code, when Slack sends one.
        #[serde(skip_serializing_if = "Option::is_none")]
        language: Option<String>,
    },
    /// Anything else (`rich_text_header`, a future type, an unreadable shape), as sent.
    #[serde(untagged)]
    Other(Value),
}

impl RichTextElement {
    fn is_blank(&self) -> bool {
        match self {
            Self::Section { elements }
            | Self::Quote { elements }
            | Self::Preformatted { elements, .. } => elements.iter().all(RichTextInline::is_blank),
            Self::List { elements, .. } => elements.iter().all(Self::is_blank),
            Self::Other(_) => false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ListStyle {
    Bullet,
    Ordered,
}

/// An inline element of a section, quote, list item or code block.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum RichTextInline {
    /// A newline is `\n` inside `text`.
    Text {
        text: String,
        #[serde(skip_serializing_if = "TextStyle::is_plain")]
        style: TextStyle,
    },
    /// `text` only when it differs from the URL; `truncated` marks such a label.
    Link {
        url: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        text: Option<String>,
        #[serde(skip_serializing_if = "is_false")]
        truncated: bool,
        #[serde(skip_serializing_if = "TextStyle::is_plain")]
        style: TextStyle,
    },
    User {
        user_id: String,
        #[serde(skip_serializing_if = "TextStyle::is_plain")]
        style: TextStyle,
    },
    Usergroup {
        usergroup_id: String,
        #[serde(skip_serializing_if = "TextStyle::is_plain")]
        style: TextStyle,
    },
    Channel {
        channel_id: String,
        #[serde(skip_serializing_if = "TextStyle::is_plain")]
        style: TextStyle,
    },
    Broadcast {
        range: BroadcastRange,
        #[serde(skip_serializing_if = "TextStyle::is_plain")]
        style: TextStyle,
    },
    /// Build with [`RichTextInline::emoji`]: a standard emoji has `unicode` (toned form
    /// included), a custom one only `name`; `skin_tone` (2 to 6) only without `unicode`.
    Emoji {
        name: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        unicode: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        skin_tone: Option<u8>,
        #[serde(skip_serializing_if = "TextStyle::is_plain")]
        style: TextStyle,
    },
    /// Anything else (`date`, `message_mention`, a future type), as sent.
    #[serde(untagged)]
    Other(Value),
}

impl RichTextInline {
    /// An emoji element as the web client writes it: `unicode` lowercased, and `skin_tone`
    /// kept only without `unicode` and only from 2 to 6.
    pub fn emoji(
        name: &str,
        unicode: Option<&str>,
        skin_tone: Option<u8>,
        style: TextStyle,
    ) -> Self {
        let unicode = unicode
            .filter(|u| !u.is_empty())
            .map(str::to_ascii_lowercase);
        let skin_tone = skin_tone.filter(|t| unicode.is_none() && (2..=6).contains(t));
        Self::Emoji {
            name: name.to_owned(),
            unicode,
            skin_tone,
            style,
        }
    }

    fn is_blank(&self) -> bool {
        matches!(self, Self::Text { text, .. } if text.trim().is_empty())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum BroadcastRange {
    Here,
    Channel,
    Everyone,
}

/// Inline style. Only the flags that are set are written; a plain style is left out.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct TextStyle {
    #[serde(skip_serializing_if = "is_false")]
    pub bold: bool,
    #[serde(skip_serializing_if = "is_false")]
    pub italic: bool,
    #[serde(skip_serializing_if = "is_false")]
    pub strike: bool,
    #[serde(skip_serializing_if = "is_false")]
    pub code: bool,
    #[serde(skip_serializing_if = "is_false")]
    pub underline: bool,
}

impl TextStyle {
    pub fn is_plain(&self) -> bool {
        *self == Self::default()
    }
}

/// The `rich_text` blocks of a message's `blocks`.
pub(crate) fn parse_rich_text(blocks: &[&Value]) -> Vec<RichTextBlock> {
    blocks
        .iter()
        .filter_map(|b| RichTextBlock::read(b))
        .collect()
}

impl Read for RichTextBlock {
    const NEEDS: &'static str = "rich_text block";

    fn read(v: &Value) -> Option<Self> {
        if str_at(v, "type")? != "rich_text" {
            return None;
        }
        Some(Self {
            block_id: raw_str_at(v, "block_id"),
            elements: elements(v, RichTextElement::of)?,
        })
    }
}

/// Every one of `elements`; `None` when it is there and not a list.
fn elements<T>(v: &Value, read: fn(&Value) -> T) -> Option<Vec<T>> {
    match v.get("elements") {
        None => Some(Vec::new()),
        Some(list) => Some(list_of(list)?.into_iter().map(read).collect()),
    }
}

impl Read for RichTextElement {
    const NEEDS: &'static str = "element";

    fn read(v: &Value) -> Option<Self> {
        Some(Self::of(v))
    }
}

impl RichTextElement {
    fn of(v: &Value) -> Self {
        let border = num_at(v, "border").unwrap_or(0);
        let inline = || elements(v, RichTextInline::of);
        let known = || {
            Some(match str_at(v, "type")?.as_str() {
                "rich_text_section" => Self::Section {
                    elements: inline()?,
                },
                "rich_text_list" => Self::List {
                    style: match str_at(v, "style").as_deref() {
                        Some("ordered") => ListStyle::Ordered,
                        Some("bullet") | None => ListStyle::Bullet,
                        Some(_) => return None,
                    },
                    indent: count_at(v, "indent"),
                    offset: count_at(v, "offset"),
                    border,
                    elements: elements(v, Self::of)?,
                },
                "rich_text_quote" => Self::Quote {
                    elements: inline()?,
                },
                "rich_text_preformatted" => Self::Preformatted {
                    elements: inline()?,
                    border,
                    language: raw_str_at(v, "language"),
                },
                _ => return None,
            })
        };
        known().unwrap_or_else(|| Self::Other(v.clone()))
    }
}

impl Read for RichTextInline {
    const NEEDS: &'static str = "element";

    fn read(v: &Value) -> Option<Self> {
        Some(Self::of(v))
    }
}

impl RichTextInline {
    fn of(v: &Value) -> Self {
        let style = TextStyle::of(v.get("style").unwrap_or(&Value::Null));
        let known = || {
            Some(match str_at(v, "type")?.as_str() {
                "text" => Self::Text {
                    text: raw_str_at(v, "text")?,
                    style,
                },
                "link" => Self::Link {
                    url: raw_str_at(v, "url")?,
                    text: raw_str_at(v, "text"),
                    truncated: bool_at(v, "truncated"),
                    style,
                },
                "user" => Self::User {
                    user_id: str_at(v, "user_id")?,
                    style,
                },
                "usergroup" => Self::Usergroup {
                    usergroup_id: str_at(v, "usergroup_id")?,
                    style,
                },
                "channel" => Self::Channel {
                    channel_id: str_at(v, "channel_id")?,
                    style,
                },
                "broadcast" => Self::Broadcast {
                    range: match str_at(v, "range")?.as_str() {
                        "here" => BroadcastRange::Here,
                        "channel" => BroadcastRange::Channel,
                        "everyone" => BroadcastRange::Everyone,
                        _ => return None,
                    },
                    style,
                },
                "emoji" => Self::Emoji {
                    name: str_at(v, "name")?,
                    unicode: str_at(v, "unicode"),
                    skin_tone: num_at(v, "skin_tone"),
                    style,
                },
                _ => return None,
            })
        };
        known().unwrap_or_else(|| Self::Other(v.clone()))
    }
}

impl TextStyle {
    fn of(v: &Value) -> Self {
        Self {
            bold: bool_at(v, "bold"),
            italic: bool_at(v, "italic"),
            strike: bool_at(v, "strike"),
            code: bool_at(v, "code"),
            underline: bool_at(v, "underline"),
        }
    }
}

fn is_false(b: &bool) -> bool {
    !*b
}

fn is_zero(n: &u32) -> bool {
    *n == 0
}
