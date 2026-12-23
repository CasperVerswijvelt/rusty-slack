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

/// What an app gets back when a control is used. It can be the app's own secret, so `Debug`
/// never prints it.
#[derive(Clone, PartialEq, Eq)]
pub struct ElementValue(pub String);

impl std::fmt::Debug for ElementValue {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("<redacted>")
    }
}

/// The dialog an app asks for before a control acts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Confirm {
    pub title: Option<String>,
    pub text: Option<BlockText>,
    pub confirm: Option<String>,
    pub deny: Option<String>,
    /// `primary` or `danger`.
    pub style: Option<String>,
}

/// One entry of a select or an overflow menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ElementOption {
    pub text: BlockText,
    pub value: Option<ElementValue>,
    pub url: Option<String>,
}

/// An interactive element of an `actions` block or a section's accessory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Element {
    Button {
        action_id: Option<String>,
        text: BlockText,
        value: Option<ElementValue>,
        url: Option<String>,
        /// `primary` or `danger`.
        style: Option<String>,
        confirm: Option<Box<Confirm>>,
        /// What a press sends back: the element as received with its `block_id`, as JSON.
        /// `None` for a button we cannot press: one that asks first or opens a link, or one
        /// outside an `actions` block. Never stored.
        raw: Option<ElementValue>,
    },
    StaticSelect {
        action_id: Option<String>,
        placeholder: Option<BlockText>,
        /// Grouped options are flattened.
        options: Vec<ElementOption>,
        initial: Option<ElementOption>,
        confirm: Option<Box<Confirm>>,
    },
    Overflow {
        action_id: Option<String>,
        options: Vec<ElementOption>,
        confirm: Option<Box<Confirm>>,
    },
    /// Pickers, legacy attachment actions, unknown and unreadable elements.
    Unsupported { label: BlockText },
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
        block_id: Option<String>,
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
    /// Inputs, unknown or unreadable blocks.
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
                .filter(|a| is_image(a))
                .and_then(image_element),
            accessory: v
                .get("accessory")
                .filter(|a| a.is_object() && !is_image(a))
                .map(element),
        },
        Some("actions") => match v.get("elements").and_then(Value::as_array) {
            Some(a) if !a.is_empty() => Block::Actions {
                block_id: str_at(v, "block_id"),
                elements: a.iter().map(|e| action_element(e, v)).collect(),
            },
            _ => Block::Other,
        },
        Some("header") => match v.get("text").and_then(text_object) {
            Some(text) => Block::Header { text },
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
                title: v.get("title").and_then(text_object),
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
    let emoji = v.get("emoji").and_then(Value::as_bool) != Some(false);
    Some(BlockText {
        text,
        mrkdwn,
        emoji,
    })
}

fn is_image(v: &Value) -> bool {
    v.get("type").and_then(Value::as_str) == Some("image")
}

fn element(v: &Value) -> Element {
    known_element(v).unwrap_or_else(|| unsupported(v))
}

/// An element of the `actions` block `block`: a button there keeps what a press sends.
fn action_element(v: &Value, block: &Value) -> Element {
    let mut e = element(v);
    if let Element::Button { raw, .. } = &mut e
        && v.get("confirm").is_none()
        && v.get("url").is_none()
        && let Some(mut o) = v.as_object().cloned()
        && let Some(block_id) = str_at(block, "block_id")
    {
        o.insert("block_id".into(), block_id.into());
        *raw = Some(ElementValue(Value::Object(o).to_string()));
    }
    e
}

/// `None` for a type not handled here, or one without what it needs.
fn known_element(v: &Value) -> Option<Element> {
    let action_id = str_at(v, "action_id");
    let confirm = v.get("confirm").and_then(confirm);
    Some(match v.get("type").and_then(Value::as_str)? {
        "button" => Element::Button {
            action_id,
            text: label_at(v, "text")?,
            value: str_at(v, "value").map(ElementValue),
            url: str_at(v, "url"),
            style: str_at(v, "style"),
            confirm,
            raw: None,
        },
        "static_select" => Element::StaticSelect {
            action_id,
            placeholder: label_at(v, "placeholder"),
            options: match v.get("option_groups").and_then(Value::as_array) {
                Some(groups) => groups.iter().filter_map(options).flatten().collect(),
                None => options(v)?,
            },
            initial: v.get("initial_option").and_then(option),
            confirm,
        },
        "overflow" => Element::Overflow {
            action_id,
            options: options(v)?,
            confirm,
        },
        _ => return None,
    })
}

/// An element that is only shown, under its own text, its placeholder or its type.
pub(super) fn unsupported(v: &Value) -> Element {
    let of_type = || {
        let words = str_at(v, "type")?.replace('_', " ");
        let mut chars = words.chars();
        Some(chars.next()?.to_uppercase().chain(chars).collect())
    };
    Element::Unsupported {
        label: label_at(v, "text")
            .or_else(|| label_at(v, "placeholder"))
            .or_else(|| str_at(v, "alt_text").map(Into::into))
            .or_else(|| of_type().map(|t: String| t.into()))
            .unwrap_or_else(|| "Control".into()),
    }
}

/// The text at `key`: a text object, or a plain string in legacy attachment actions.
fn label_at(v: &Value, key: &str) -> Option<BlockText> {
    str_at(v, key)
        .map(Into::into)
        .or_else(|| text_object(v.get(key)?))
}

fn options(v: &Value) -> Option<Vec<ElementOption>> {
    let list = v.get("options")?.as_array()?;
    Some(list.iter().filter_map(option).collect())
}

fn option(v: &Value) -> Option<ElementOption> {
    Some(ElementOption {
        text: label_at(v, "text")?,
        value: str_at(v, "value").map(ElementValue),
        url: str_at(v, "url"),
    })
}

fn confirm(v: &Value) -> Option<Box<Confirm>> {
    v.is_object().then(|| {
        Box::new(Confirm {
            title: label_at(v, "title").map(|t| t.text),
            text: v.get("text").and_then(text_object),
            confirm: label_at(v, "confirm").map(|t| t.text),
            deny: label_at(v, "deny").map(|t| t.text),
            style: str_at(v, "style"),
        })
    })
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
