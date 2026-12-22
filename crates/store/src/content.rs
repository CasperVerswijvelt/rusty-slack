//! Rich message content as cached: link unfurls, bot attachments, forwarded cards and Block
//! Kit blocks. Plain serialisable copies of what the API crate reads (the store does not
//! depend on it); one JSON column each. The only secret here can be a control's value, which is
//! the posting app's own: see [`ElementValue`].

use serde::{Deserialize, Serialize};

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
    /// Blocks inside the attachment (v2 cards).
    #[serde(default)]
    pub blocks: Vec<BlockRecord>,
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

/// What an app gets back when a control is used. It can be the app's own secret, so `Debug`
/// never prints it.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ElementValue(pub String);

impl std::fmt::Debug for ElementValue {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("<redacted>")
    }
}

/// The dialog an app asks for before a control acts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConfirmRecord {
    pub title: Option<String>,
    pub text: Option<BlockTextRecord>,
    pub confirm: Option<String>,
    pub deny: Option<String>,
    pub style: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ElementOptionRecord {
    pub text: BlockTextRecord,
    pub value: Option<ElementValue>,
    pub url: Option<String>,
}

/// An interactive element of an `actions` block or a section's accessory.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ElementRecord {
    Button {
        action_id: Option<String>,
        text: BlockTextRecord,
        value: Option<ElementValue>,
        url: Option<String>,
        /// `primary` or `danger`.
        style: Option<String>,
        confirm: Option<Box<ConfirmRecord>>,
    },
    StaticSelect {
        action_id: Option<String>,
        placeholder: Option<BlockTextRecord>,
        options: Vec<ElementOptionRecord>,
        initial: Option<ElementOptionRecord>,
        confirm: Option<Box<ConfirmRecord>>,
    },
    Overflow {
        action_id: Option<String>,
        options: Vec<ElementOptionRecord>,
        confirm: Option<Box<ConfirmRecord>>,
    },
    Unsupported {
        label: BlockTextRecord,
    },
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
        block_id: Option<String>,
        elements: Vec<ElementRecord>,
    },
    Header {
        text: BlockTextRecord,
    },
    Context {
        elements: Vec<ContextElementRecord>,
    },
    Divider,
    Image {
        url: String,
        alt: Option<String>,
        title: Option<BlockTextRecord>,
        width: Option<u32>,
        height: Option<u32>,
    },
    /// Inputs, unknown or unreadable: kept so a message with only these is known to have
    /// blocks, never drawn.
    Other,
}
