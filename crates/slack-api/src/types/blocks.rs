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

/// A button of an `actions` block. One with a `confirm` step or a `url` is not read: a press
/// must ask first, or open a page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Button {
    pub label: String,
    /// `primary` or `danger`.
    pub style: Option<String>,
    /// What a press sends back: the element as received with its `block_id`, as JSON.
    pub action: String,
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
    /// The buttons of an `actions` block; its menus and inputs are left out.
    Actions(Vec<Button>),
    /// Other interactive, unknown or unreadable blocks.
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
        Some("actions") => {
            let elements = v.get("elements").and_then(Value::as_array);
            let buttons = elements.into_iter().flatten();
            match buttons.filter_map(|e| button(e, v)).collect::<Vec<_>>() {
                none if none.is_empty() => Block::Other,
                buttons => Block::Actions(buttons),
            }
        }
        _ => Block::Other,
    })
}

fn button(v: &Value, block: &Value) -> Option<Button> {
    let plain = v.get("type").and_then(Value::as_str) == Some("button")
        && v.get("confirm").is_none()
        && v.get("url").is_none();
    let mut action = v.as_object().filter(|_| plain)?.clone();
    action.insert("block_id".into(), str_at(block, "block_id")?.into());
    Some(Button {
        label: text_object(v.get("text")?)?.text,
        style: str_at(v, "style"),
        action: Value::Object(action).to_string(),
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
