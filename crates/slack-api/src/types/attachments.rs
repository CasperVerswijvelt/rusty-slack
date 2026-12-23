//! Message attachments: link unfurls, bot attachments and forwarded-message cards. Read
//! leniently from JSON: a field of the wrong type reads as missing, an entry that is not an
//! object is skipped, so one bad attachment never drops the message.

use serde::Deserialize;
use serde_json::Value;

use super::File;
use super::blocks::{Block, parse_blocks};
use super::elements::Element;
use super::value::{bool_at, int_at, str_at, ts_at};

/// One `fields[]` entry.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AttachmentField {
    pub title: Option<String>,
    pub value: Option<String>,
    pub short: bool,
}

/// A legacy attachment. Every field may be missing.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Attachment {
    /// 1-based position; renumbered by Slack after a removal.
    pub id: Option<i64>,
    pub fallback: Option<String>,
    pub pretext: Option<String>,
    pub title: Option<String>,
    pub title_link: Option<String>,
    pub text: Option<String>,
    pub footer: Option<String>,
    pub footer_icon: Option<String>,
    /// Unix seconds or a message ts, as text.
    pub ts: Option<String>,
    /// Hex without `#`, or `good`, `warning`, `danger`.
    pub color: Option<String>,
    pub from_url: Option<String>,
    pub original_url: Option<String>,
    pub service_name: Option<String>,
    pub service_icon: Option<String>,
    pub is_app_unfurl: bool,
    pub author_name: Option<String>,
    pub author_icon: Option<String>,
    pub author_link: Option<String>,
    pub author_id: Option<String>,
    pub author_subname: Option<String>,
    pub image_url: Option<String>,
    pub image_width: Option<u32>,
    pub image_height: Option<u32>,
    pub thumb_url: Option<String>,
    pub fields: Vec<AttachmentField>,
    /// A forwarded message (`chat.shareMessage`).
    pub is_share: bool,
    /// A message permalink unfurl or a forward.
    pub is_msg_unfurl: bool,
    pub is_reply_unfurl: bool,
    pub channel_id: Option<String>,
    pub channel_name: Option<String>,
    /// The blocks of the first `message_blocks` entry: the source message's content.
    pub message_blocks: Vec<Block>,
    pub files: Vec<File>,
    /// The bot and the app that posted the attachment, when Slack names them.
    pub bot_id: Option<String>,
    pub app_id: Option<String>,
    /// What the app calls the attachment, on one with legacy `actions`.
    pub callback_id: Option<String>,
    /// Blocks inside the attachment (v2 cards), then its legacy `actions` as one more block.
    pub blocks: Vec<Block>,
}

/// The attachments of `value`: objects only. `None` when it is not an array.
pub(crate) fn parse_attachments(value: &Value) -> Option<Vec<Attachment>> {
    Some(
        value
            .as_array()?
            .iter()
            .filter(|a| a.is_object())
            .zip(1..)
            .map(|(a, position)| Attachment::from_value(a, position))
            .collect(),
    )
}

impl Attachment {
    /// `position` stands in for a missing `id`.
    fn from_value(v: &Value, position: i64) -> Self {
        let text = |key: &str| str_at(v, key);
        let size = |key: &str| int_at(v, key).and_then(|n| u32::try_from(n).ok());
        let mut blocks = v.get("blocks").map(parse_blocks).unwrap_or_default();
        if let Some(actions) = v.get("actions").and_then(Value::as_array)
            && !actions.is_empty()
        {
            blocks.push(Block::Actions {
                elements: actions
                    .iter()
                    .map(|a| {
                        let id = int_at(v, "id").unwrap_or(position);
                        Element::from_legacy(a, text("callback_id"), id)
                    })
                    .collect(),
            });
        }
        Self {
            id: int_at(v, "id"),
            fallback: text("fallback"),
            pretext: text("pretext"),
            title: text("title"),
            title_link: text("title_link"),
            text: text("text"),
            footer: text("footer"),
            footer_icon: text("footer_icon"),
            ts: ts_at(v, "ts"),
            color: text("color"),
            from_url: text("from_url"),
            original_url: text("original_url"),
            service_name: text("service_name"),
            service_icon: text("service_icon"),
            is_app_unfurl: bool_at(v, "is_app_unfurl"),
            author_name: text("author_name"),
            author_icon: text("author_icon"),
            author_link: text("author_link"),
            author_id: text("author_id"),
            author_subname: text("author_subname"),
            image_url: text("image_url"),
            image_width: size("image_width"),
            image_height: size("image_height"),
            thumb_url: text("thumb_url"),
            fields: v
                .get("fields")
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .filter(|f| f.is_object())
                        .map(|f| AttachmentField {
                            title: str_at(f, "title"),
                            value: str_at(f, "value"),
                            short: bool_at(f, "short"),
                        })
                        .collect()
                })
                .unwrap_or_default(),
            is_share: bool_at(v, "is_share"),
            is_msg_unfurl: bool_at(v, "is_msg_unfurl"),
            is_reply_unfurl: bool_at(v, "is_reply_unfurl"),
            channel_id: text("channel_id"),
            channel_name: text("channel_name"),
            message_blocks: v
                .pointer("/message_blocks/0/message/blocks")
                .map(parse_blocks)
                .unwrap_or_default(),
            files: v
                .get("files")
                .and_then(Value::as_array)
                .map(|a| a.iter().filter_map(|f| File::deserialize(f).ok()).collect())
                .unwrap_or_default(),
            bot_id: text("bot_id"),
            app_id: text("app_id"),
            callback_id: text("callback_id"),
            blocks,
        }
    }
}
