//! Block Kit blocks of a message or attachment, read leniently from JSON: a block that
//! cannot be read is [`Block::Other`], never an error. One this client does not draw becomes a
//! section of its words (`words.rs`).

use serde_json::Value;

use super::elements::Element;
use super::rich_text::RichTextBlock;
use super::table::{Table, table};
use super::value::{flag_at, list_at, num_at, str_at};
use super::words::words;
use crate::decode::Read;

/// A Block Kit text object. `mrkdwn` is false for `plain_text`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlockText {
    pub text: String,
    pub mrkdwn: bool,
    /// False on a `plain_text` that wants its `:name:` codes left as text.
    pub emoji: bool,
}

/// A `plain_text` of `text`, as one built in code or sent as a bare string.
impl From<String> for BlockText {
    fn from(text: String) -> Self {
        Self {
            text,
            mrkdwn: false,
            emoji: true,
        }
    }
}

impl From<&str> for BlockText {
    fn from(text: &str) -> Self {
        text.to_string().into()
    }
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
    /// An `image` accessory is `accessory_image`, any other one `accessory`.
    Section {
        text: Option<BlockText>,
        fields: Vec<BlockText>,
        accessory_image: Option<BlockImage>,
        accessory: Option<Element>,
    },
    Actions {
        elements: Vec<Element>,
    },
    Header {
        text: BlockText,
    },
    Context {
        elements: Vec<ContextElement>,
    },
    Divider,
    Image {
        url: String,
        alt: Option<String>,
        title: Option<BlockText>,
        width: Option<u32>,
        height: Option<u32>,
    },
    Table(Box<Table>),
    /// A `markdown` block: standard Markdown, as sent.
    Markdown(String),
    /// Beside other blocks, or where no text says the same.
    RichText(RichTextBlock),
    /// Unknown or unreadable, and without a word to show.
    Other,
}

/// One block per entry. None when all are `rich_text`: the text beside them says the same, and
/// `Message::rich_text` has them.
pub(crate) fn parse_blocks(blocks: &[&Value]) -> Vec<Block> {
    let rich = |b: &&Value| b.get("type").and_then(Value::as_str) == Some("rich_text");
    match blocks.iter().all(rich) {
        true => Vec::new(),
        false => every_block(blocks),
    }
}

/// [`parse_blocks`] where no text says the same.
pub(super) fn every_block(blocks: &[&Value]) -> Vec<Block> {
    blocks.iter().map(|b| parse_block(b)).collect()
}

pub(super) fn parse_block(v: &Value) -> Block {
    match v.get("type").and_then(Value::as_str) {
        Some("rich_text") => RichTextBlock::read(v).map_or(Block::Other, Block::RichText),
        Some("section") => Block::Section {
            text: v.get("text").and_then(text_object),
            fields: (list_at(v, "fields").into_iter())
                .filter_map(text_object)
                .collect(),
            accessory_image: v
                .get("accessory")
                .filter(|a| is_image(a))
                .and_then(image_element),
            accessory: v
                .get("accessory")
                .filter(|a| a.is_object() && !is_image(a))
                .map(|a| Element::from_value(a, str_at(v, "block_id"))),
        },
        Some("actions") => {
            let elements = list_at(v, "elements");
            if elements.is_empty() {
                return Block::Other;
            }
            let of_block = |e| Element::from_value(e, str_at(v, "block_id"));
            Block::Actions {
                elements: elements.into_iter().map(of_block).collect(),
            }
        }
        Some("header") => match v.get("text").and_then(text_object) {
            Some(text) => Block::Header { text },
            None => worded(v),
        },
        Some("context") => Block::Context {
            elements: (list_at(v, "elements").into_iter())
                .filter_map(context_element)
                .collect(),
        },
        Some("divider") => Block::Divider,
        Some("image") => match image_url(v) {
            Some(url) => Block::Image {
                url,
                alt: str_at(v, "alt_text"),
                title: v.get("title").and_then(text_object),
                width: num_at(v, "image_width"),
                height: num_at(v, "image_height"),
            },
            None => worded(v),
        },
        Some("table" | "data_table") => {
            table(v).map_or_else(|| worded(v), |t| Block::Table(Box::new(t)))
        }
        Some("markdown") => match str_at(v, "text") {
            Some(text) if !text.trim().is_empty() => Block::Markdown(text),
            _ => worded(v),
        },
        _ => worded(v),
    }
}

/// The block's own words as a section.
fn worded(v: &Value) -> Block {
    match words(v).filter(|_| v.is_object()) {
        Some(text) => Block::Section {
            text: Some(text),
            fields: Vec::new(),
            accessory_image: None,
            accessory: None,
        },
        None => Block::Other,
    }
}

/// `image_url`, else the address of the Slack file it shows.
fn image_url(v: &Value) -> Option<String> {
    str_at(v, "image_url").or_else(|| str_at(v.get("slack_file")?, "url"))
}

pub(super) fn text_object(v: &Value) -> Option<BlockText> {
    let text = str_at(v, "text")?;
    let mrkdwn = v.get("type").and_then(Value::as_str) == Some("mrkdwn");
    let emoji = flag_at(v, "emoji") != Some(false);
    Some(BlockText {
        text,
        mrkdwn,
        emoji,
    })
}

fn is_image(v: &Value) -> bool {
    v.get("type").and_then(Value::as_str) == Some("image")
}

fn image_element(v: &Value) -> Option<BlockImage> {
    Some(BlockImage {
        url: image_url(v)?,
        alt: str_at(v, "alt_text"),
    })
}

fn context_element(v: &Value) -> Option<ContextElement> {
    match v.get("type").and_then(Value::as_str)? {
        "image" => image_element(v)
            .map(|i| ContextElement::Image {
                url: i.url,
                alt: i.alt,
            })
            .or_else(|| words(v).map(ContextElement::Text)),
        "mrkdwn" | "plain_text" => text_object(v).map(ContextElement::Text),
        _ => words(v).map(ContextElement::Text),
    }
}
