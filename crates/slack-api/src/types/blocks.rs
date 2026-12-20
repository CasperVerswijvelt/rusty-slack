//! Block Kit blocks of a message or attachment, read leniently from JSON: a block that
//! cannot be read is [`Block::Other`], never an error. `rich_text` (what composers send)
//! is left out here: `rich_text.rs` reads it into `Message::rich_text`.

use serde_json::Value;

use super::value::{int_at, str_at};

/// A Block Kit text object. `mrkdwn` is false for `plain_text`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlockText {
    pub text: String,
    pub mrkdwn: bool,
}

/// An image with its alt text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlockImage {
    pub url: String,
    pub alt: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ContextElement {
    Image { url: String, alt: Option<String> },
    Text(BlockText),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Block {
    /// `accessory_image` is set only for an `image` accessory; other accessories are not drawn.
    Section {
        text: Option<BlockText>,
        fields: Vec<BlockText>,
        accessory_image: Option<BlockImage>,
    },
    Header {
        text: String,
    },
    Context {
        elements: Vec<ContextElement>,
    },
    Divider,
    Image {
        url: String,
        alt: Option<String>,
        title: Option<String>,
        width: Option<u32>,
        height: Option<u32>,
    },
    /// Interactive, unknown or unreadable blocks.
    Other,
}

/// The blocks of `blocks`: `rich_text` entries are left to `Message::rich_text`, every other
/// entry gives one block. Anything but an array gives none.
pub(crate) fn parse_blocks(blocks: &Value) -> Vec<Block> {
    blocks
        .as_array()
        .map(|a| a.iter().filter_map(parse_block).collect())
        .unwrap_or_default()
}

fn parse_block(v: &Value) -> Option<Block> {
    Some(match v.get("type").and_then(Value::as_str) {
        Some("rich_text") => return None,
        Some("section") => Block::Section {
            text: v.get("text").and_then(text_object),
            fields: v
                .get("fields")
                .and_then(Value::as_array)
                .map(|a| a.iter().filter_map(text_object).collect())
                .unwrap_or_default(),
            accessory_image: v
                .get("accessory")
                .filter(|a| a.get("type").and_then(Value::as_str) == Some("image"))
                .and_then(image_element),
        },
        Some("header") => match v.get("text").and_then(text_object) {
            Some(t) => Block::Header { text: t.text },
            None => Block::Other,
        },
        Some("context") => Block::Context {
            elements: v
                .get("elements")
                .and_then(Value::as_array)
                .map(|a| a.iter().filter_map(context_element).collect())
                .unwrap_or_default(),
        },
        Some("divider") => Block::Divider,
        Some("image") => match str_at(v, "image_url") {
            Some(url) => Block::Image {
                url,
                alt: str_at(v, "alt_text"),
                title: v.get("title").and_then(text_object).map(|t| t.text),
                width: int_at(v, "image_width").and_then(|n| u32::try_from(n).ok()),
                height: int_at(v, "image_height").and_then(|n| u32::try_from(n).ok()),
            },
            None => Block::Other,
        },
        _ => Block::Other,
    })
}

fn text_object(v: &Value) -> Option<BlockText> {
    let text = str_at(v, "text")?;
    let mrkdwn = v.get("type").and_then(Value::as_str) == Some("mrkdwn");
    Some(BlockText { text, mrkdwn })
}

fn image_element(v: &Value) -> Option<BlockImage> {
    Some(BlockImage {
        url: str_at(v, "image_url")?,
        alt: str_at(v, "alt_text"),
    })
}

fn context_element(v: &Value) -> Option<ContextElement> {
    match v.get("type").and_then(Value::as_str)? {
        "image" => image_element(v).map(|i| ContextElement::Image {
            url: i.url,
            alt: i.alt,
        }),
        "mrkdwn" | "plain_text" => text_object(v).map(ContextElement::Text),
        _ => None,
    }
}
