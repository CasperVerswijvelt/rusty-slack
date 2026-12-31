//! Rich message content as cached: link unfurls, bot attachments, forwarded cards and Block
//! Kit blocks. Plain serialisable copies of what the API crate reads (the store does not
//! depend on it); one JSON column each. The only secret here can be a control's value, which is
//! the posting app's own: see [`crate::ElementValue`].

use serde::{Deserialize, Serialize};

use crate::{ElementRecord, FileRecord};

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AttachmentFieldRecord {
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub value: Option<String>,
    #[serde(default)]
    pub short: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AttachmentRecord {
    /// 1-based position in the message.
    #[serde(default)]
    pub id: Option<i64>,
    #[serde(default)]
    pub fallback: Option<String>,
    #[serde(default)]
    pub pretext: Option<String>,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub title_link: Option<String>,
    #[serde(default)]
    pub text: Option<String>,
    #[serde(default)]
    pub footer: Option<String>,
    #[serde(default)]
    pub footer_icon: Option<String>,
    /// Unix seconds or a message ts, as text.
    #[serde(default)]
    pub ts: Option<String>,
    /// Hex without `#`, or `good`, `warning`, `danger`.
    #[serde(default)]
    pub color: Option<String>,
    #[serde(default)]
    pub from_url: Option<String>,
    #[serde(default)]
    pub original_url: Option<String>,
    #[serde(default)]
    pub service_name: Option<String>,
    #[serde(default)]
    pub service_icon: Option<String>,
    #[serde(default)]
    pub author_name: Option<String>,
    #[serde(default)]
    pub author_icon: Option<String>,
    #[serde(default)]
    pub author_link: Option<String>,
    #[serde(default)]
    pub author_id: Option<String>,
    #[serde(default)]
    pub image_url: Option<String>,
    #[serde(default)]
    pub image_width: Option<u32>,
    #[serde(default)]
    pub image_height: Option<u32>,
    #[serde(default)]
    pub thumb_url: Option<String>,
    #[serde(default)]
    pub thumb_width: Option<u32>,
    #[serde(default)]
    pub thumb_height: Option<u32>,
    #[serde(default)]
    pub fields: Vec<AttachmentFieldRecord>,
    #[serde(default)]
    pub is_share: bool,
    #[serde(default)]
    pub is_msg_unfurl: bool,
    #[serde(default)]
    pub is_reply_unfurl: bool,
    #[serde(default)]
    pub channel_id: Option<String>,
    #[serde(default)]
    pub channel_name: Option<String>,
    /// The source message's blocks, on a forward.
    #[serde(default)]
    pub message_blocks: Vec<BlockRecord>,
    /// The bot and the app that posted the attachment, when Slack names them.
    #[serde(default)]
    pub bot_id: Option<String>,
    #[serde(default)]
    pub app_id: Option<String>,
    /// What the app calls the attachment, on one with legacy `actions`.
    #[serde(default)]
    pub callback_id: Option<String>,
    /// Blocks inside the attachment (v2 cards), then its legacy `actions` as one more block.
    #[serde(default)]
    pub blocks: Vec<BlockRecord>,
    #[serde(default)]
    pub files: Vec<FileRecord>,
}

/// A Block Kit text object. `mrkdwn` is false for `plain_text`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BlockTextRecord {
    pub text: String,
    #[serde(default)]
    pub mrkdwn: bool,
    /// False on a `plain_text` that wants its `:name:` codes left as text.
    pub emoji: bool,
}

/// A `plain_text` of `text`, as one built in code or sent as a bare string.
impl From<String> for BlockTextRecord {
    fn from(text: String) -> Self {
        Self {
            text,
            mrkdwn: false,
            emoji: true,
        }
    }
}

impl From<&str> for BlockTextRecord {
    fn from(text: &str) -> Self {
        text.to_string().into()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BlockImageRecord {
    pub url: String,
    #[serde(default)]
    pub alt: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ContextElementRecord {
    Image { url: String, alt: Option<String> },
    Text(BlockTextRecord),
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum TableAlignRecord {
    #[default]
    Left,
    Center,
    Right,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TableColumnRecord {
    pub align: TableAlignRecord,
    pub wrapped: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum TableCellRecord {
    Text(String),
    Mrkdwn(String),
    /// A `rich_text` block, as in [`BlockRecord::RichText`].
    Rich(serde_json::Value),
}

/// A `table` or `data_table` block.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TableRecord {
    /// The whole table as mrkdwn, a line per row.
    pub words: String,
    #[serde(default)]
    pub caption: Option<String>,
    #[serde(default)]
    pub columns: Vec<TableColumnRecord>,
    pub rows: Vec<Vec<TableCellRecord>>,
    #[serde(default)]
    pub row_header: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum BlockRecord {
    Section {
        text: Option<BlockTextRecord>,
        fields: Vec<BlockTextRecord>,
        accessory_image: Option<BlockImageRecord>,
        accessory: Option<ElementRecord>,
    },
    Actions {
        elements: Vec<ElementRecord>,
    },
    Header {
        text: BlockTextRecord,
    },
    Context {
        elements: Vec<ContextElementRecord>,
    },
    Divider,
    Table(Box<TableRecord>),
    /// A `markdown` block's text, parsed when drawn and read.
    Markdown(String),
    Image {
        url: String,
        alt: Option<String>,
        title: Option<BlockTextRecord>,
        width: Option<u32>,
        height: Option<u32>,
    },
    /// A `rich_text` block beside others, as in [`crate::MessageRecord::rich_text`].
    RichText(serde_json::Value),
    /// Unknown or unreadable, without a word to show: kept so that the message's text can stand
    /// in for it.
    Other,
}
