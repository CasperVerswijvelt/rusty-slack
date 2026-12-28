//! Message attachments: link unfurls, bot attachments and forwarded-message cards. An
//! entry that is not an object is left out.

use std::cell::Cell;

use serde_json::Value;

use super::File;
use super::blocks::{Block, every_block, parse_blocks};
use super::elements::Element;
use super::value::{bool_at, int_at, items, items_at, list_at, list_of, num_at, str_at, time_at};
use crate::decode::Read;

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
    pub thumb_width: Option<u32>,
    pub thumb_height: Option<u32>,
    pub fields: Vec<AttachmentField>,
    /// A forwarded message (`chat.shareMessage`).
    pub is_share: bool,
    /// A message permalink unfurl or a forward.
    pub is_msg_unfurl: bool,
    pub is_reply_unfurl: bool,
    pub channel_id: Option<String>,
    pub channel_name: Option<String>,
    /// The blocks of every `message_blocks` entry: the source message's content.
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

/// The attachments of `value`: objects only. `None` when it is not a list.
pub(crate) fn parse_attachments(value: &Value) -> Option<Vec<Attachment>> {
    let position = Cell::new(0);
    Some(items(list_of(value)?, "attachments", |a| {
        position.set(position.get() + 1);
        Some(Attachment::from_value(a, position.get()))
    }))
}

/// What Slack writes as the `fallback` of an attachment that has none.
const NO_FALLBACK: &str = "[no preview available]";

impl Attachment {
    /// `position` stands in for a missing `id`.
    fn from_value(v: &Value, position: i64) -> Self {
        let text = |key: &str| str_at(v, key);
        let size = |key: &str| num_at(v, key);
        // A text beside only `rich_text` says the same, and names its channels.
        let read = |blocks: &[&Value]| match str_at(v, "text") {
            Some(_) => parse_blocks(blocks),
            None => every_block(blocks),
        };
        let mut blocks = read(&list_at(v, "blocks"));
        let actions = list_at(v, "actions");
        if !actions.is_empty() {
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
        let mut source = Vec::new();
        for entry in list_at(v, "message_blocks") {
            source.extend(list_at(entry.get("message").unwrap_or(entry), "blocks"));
        }
        Self {
            id: int_at(v, "id"),
            fallback: text("fallback").filter(|f| f != NO_FALLBACK),
            pretext: text("pretext"),
            title: text("title"),
            title_link: text("title_link"),
            text: text("text"),
            footer: text("footer"),
            footer_icon: text("footer_icon"),
            ts: time_at(v, "ts"),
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
            thumb_width: size("thumb_width"),
            thumb_height: size("thumb_height"),
            fields: items_at(v, "fields", |f| {
                Some(AttachmentField {
                    title: str_at(f, "title"),
                    value: str_at(f, "value"),
                    short: bool_at(f, "short"),
                })
            }),
            is_share: bool_at(v, "is_share"),
            is_msg_unfurl: bool_at(v, "is_msg_unfurl"),
            is_reply_unfurl: bool_at(v, "is_reply_unfurl"),
            channel_id: text("channel_id"),
            channel_name: text("channel_name"),
            message_blocks: read(&source),
            files: items_at(v, "files", File::read),
            bot_id: text("bot_id"),
            app_id: text("app_id"),
            callback_id: text("callback_id"),
            blocks,
        }
    }
}
