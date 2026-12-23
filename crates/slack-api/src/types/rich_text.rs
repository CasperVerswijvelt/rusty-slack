//! `rich_text` blocks: what Slack's composer sends and what messages carry. Field names and
//! which fields are always written follow the web client (docs reference, "Sending rich
//! text"). An element this client cannot read is kept as `Other` and written back unchanged.
//! Read-only style flags Slack adds (`highlight`, `client_highlight`, `unlink`) are dropped.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// One `rich_text` block. `block_id` is left out when `None` (command arguments have none).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename = "rich_text")]
pub struct RichTextBlock {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub block_id: Option<String>,
    #[serde(default)]
    pub elements: Vec<RichTextElement>,
}

impl RichTextBlock {
    /// Whether the block holds nothing but whitespace text.
    pub fn is_blank(&self) -> bool {
        self.elements.iter().all(RichTextElement::is_blank)
    }
}

/// A top-level element of a `rich_text` block.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum RichTextElement {
    #[serde(rename = "rich_text_section")]
    Section {
        #[serde(default)]
        elements: Vec<RichTextInline>,
    },
    /// Items are sections. `indent` 0 is the base level; `offset` resumes ordered numbering
    /// after a nested list; `border` 1 is a list inside a quote.
    #[serde(rename = "rich_text_list")]
    List {
        style: ListStyle,
        #[serde(default)]
        indent: u32,
        #[serde(default, skip_serializing_if = "is_zero")]
        offset: u32,
        #[serde(default)]
        border: u8,
        #[serde(default)]
        elements: Vec<RichTextElement>,
    },
    #[serde(rename = "rich_text_quote")]
    Quote {
        #[serde(default)]
        elements: Vec<RichTextInline>,
    },
    /// A code block: text elements only. `border` 1 is a code block inside a quote.
    #[serde(rename = "rich_text_preformatted")]
    Preformatted {
        #[serde(default)]
        elements: Vec<RichTextInline>,
        #[serde(default)]
        border: u8,
        /// The syntax name of the code, when Slack sends one.
        #[serde(default, skip_serializing_if = "Option::is_none")]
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ListStyle {
    Bullet,
    Ordered,
}

/// An inline element of a section, quote, list item or code block.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum RichTextInline {
    /// A newline is `\n` inside `text`.
    Text {
        text: String,
        #[serde(default, skip_serializing_if = "TextStyle::is_plain")]
        style: TextStyle,
    },
    /// `text` only when it differs from the URL; `truncated` marks such a label.
    Link {
        url: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        text: Option<String>,
        #[serde(default, skip_serializing_if = "is_false")]
        truncated: bool,
        #[serde(default, skip_serializing_if = "TextStyle::is_plain")]
        style: TextStyle,
    },
    User {
        user_id: String,
        #[serde(default, skip_serializing_if = "TextStyle::is_plain")]
        style: TextStyle,
    },
    Usergroup {
        usergroup_id: String,
        #[serde(default, skip_serializing_if = "TextStyle::is_plain")]
        style: TextStyle,
    },
    Channel {
        channel_id: String,
        #[serde(default, skip_serializing_if = "TextStyle::is_plain")]
        style: TextStyle,
    },
    Broadcast {
        range: BroadcastRange,
        #[serde(default, skip_serializing_if = "TextStyle::is_plain")]
        style: TextStyle,
    },
    /// Build with [`RichTextInline::emoji`]: a standard emoji has `unicode` (toned form
    /// included), a custom one only `name`; `skin_tone` (2 to 6) only without `unicode`.
    Emoji {
        name: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        unicode: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        skin_tone: Option<u8>,
        #[serde(default, skip_serializing_if = "TextStyle::is_plain")]
        style: TextStyle,
    },
    /// Anything else (`date`, `message_mention`, a future type), as sent.
    #[serde(untagged)]
    Other(Value),
}

impl RichTextInline {
    /// An emoji element as the web client writes it: `unicode` lowercased, and `skin_tone`
    /// kept only without `unicode` and only from 2 to 6.
    pub fn emoji(name: &str, unicode: Option<&str>, skin_tone: Option<u8>) -> Self {
        let unicode = unicode
            .filter(|u| !u.is_empty())
            .map(str::to_ascii_lowercase);
        let skin_tone = skin_tone.filter(|t| unicode.is_none() && (2..=6).contains(t));
        Self::Emoji {
            name: name.to_owned(),
            unicode,
            skin_tone,
            style: TextStyle::default(),
        }
    }

    /// The element with `new` as its style; `Other` is as it was.
    pub fn styled(mut self, new: TextStyle) -> Self {
        match &mut self {
            Self::Text { style, .. }
            | Self::Link { style, .. }
            | Self::User { style, .. }
            | Self::Usergroup { style, .. }
            | Self::Channel { style, .. }
            | Self::Broadcast { style, .. }
            | Self::Emoji { style, .. } => *style = new,
            Self::Other(_) => {}
        }
        self
    }

    fn is_blank(&self) -> bool {
        matches!(self, Self::Text { text, .. } if text.trim().is_empty())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BroadcastRange {
    Here,
    Channel,
    Everyone,
}

/// Inline style. Only the flags that are set are written; a plain style is left out.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TextStyle {
    #[serde(default, skip_serializing_if = "is_false")]
    pub bold: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub italic: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub strike: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub code: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub underline: bool,
}

impl TextStyle {
    pub fn is_plain(&self) -> bool {
        *self == Self::default()
    }
}

/// The `rich_text` blocks of a message's `blocks`. A block that cannot be read is skipped.
pub(crate) fn parse_rich_text(blocks: &Value) -> Vec<RichTextBlock> {
    blocks
        .as_array()
        .into_iter()
        .flatten()
        .filter(|b| b.get("type").and_then(Value::as_str) == Some("rich_text"))
        .filter_map(|b| RichTextBlock::deserialize(b).ok())
        .collect()
}

fn is_false(b: &bool) -> bool {
    !*b
}

fn is_zero(n: &u32) -> bool {
    *n == 0
}
