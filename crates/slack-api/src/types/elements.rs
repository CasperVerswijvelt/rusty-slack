//! The controls of Block Kit blocks and of legacy attachment `actions`, read leniently from
//! JSON into one shape: a control that cannot be read is [`Element::Unsupported`].

use serde_json::Value;

use super::blocks::{BlockText, text_object};
use super::value::{bool_at, int_at, str_at, strs_at, ts_at};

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

/// One entry of a menu, checkbox group or radio group.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ElementOption {
    /// A `rich_text` label as plain text.
    pub text: BlockText,
    pub description: Option<BlockText>,
    pub value: Option<ElementValue>,
    pub url: Option<String>,
    /// The option as received, as JSON: a choice echoes it.
    pub raw: ElementValue,
}

/// Options under a heading, or all options of a menu without groups (no `label`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OptionGroup {
    pub label: Option<BlockText>,
    pub options: Vec<ElementOption>,
}

/// What names a control of a legacy attachment `actions` list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LegacyIds {
    pub callback_id: Option<String>,
    pub attachment_id: i64,
    /// The action's own `id`.
    pub id: Option<String>,
    pub name: Option<String>,
}

/// What every control has.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ControlInfo {
    pub action_id: Option<String>,
    /// The `block_id` of the block it is in.
    pub block_id: Option<String>,
    pub confirm: Option<Box<Confirm>>,
    /// Set on a legacy attachment action, which has no `action_id` and `block_id`.
    pub legacy: Option<Box<LegacyIds>>,
    /// The element as received, as JSON. `None` on a link button: it only opens its link.
    pub raw: Option<ElementValue>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ButtonElement {
    pub info: ControlInfo,
    pub text: BlockText,
    pub value: Option<ElementValue>,
    pub url: Option<String>,
    /// `primary` or `danger`.
    pub style: Option<String>,
}

/// Which conversations a conversations menu lists.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ConversationFilter {
    /// `im`, `mpim`, `private`, `public`; empty for all.
    pub include: Vec<String>,
    pub exclude_external: bool,
    pub exclude_bots: bool,
}

/// Where a menu's options come from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SelectSource {
    /// The element's own [`SelectElement::groups`].
    Static,
    /// The app, asked once this many characters are typed.
    External {
        min_query_length: u32,
    },
    Users,
    Conversations {
        filter: Option<ConversationFilter>,
    },
    Channels,
}

/// Choices of a menu: options, or the ids of users, conversations or channels.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Picks {
    Options(Vec<ElementOption>),
    Ids(Vec<String>),
}

/// A menu of one (`multi` false) or more choices, of any source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SelectElement {
    pub info: ControlInfo,
    pub multi: bool,
    /// Of a multi select.
    pub max_selected: Option<u32>,
    pub source: SelectSource,
    /// A legacy menu's own `text`.
    pub placeholder: Option<BlockText>,
    /// Empty unless the source is [`SelectSource::Static`].
    pub groups: Vec<OptionGroup>,
    pub initial: Picks,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OverflowElement {
    pub info: ControlInfo,
    pub options: Vec<ElementOption>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PickerKind {
    Date,
    Time,
    DateTime,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PickerElement {
    pub info: ControlInfo,
    pub kind: PickerKind,
    pub placeholder: Option<BlockText>,
    /// `YYYY-MM-DD`, `HH:mm` or unix seconds.
    pub initial: Option<String>,
}

/// Checkboxes, or radio buttons.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChoicesElement {
    pub info: ControlInfo,
    pub radio: bool,
    pub options: Vec<ElementOption>,
    pub initial: Vec<ElementOption>,
}

/// An interactive element of an `actions` block, a section's accessory or a legacy action.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Element {
    Button(ButtonElement),
    Select(Box<SelectElement>),
    Overflow(OverflowElement),
    Picker(PickerElement),
    Choices(ChoicesElement),
    /// Unknown and unreadable elements.
    Unsupported {
        label: BlockText,
    },
}

/// Typed characters an external menu needs before it asks, when the app does not say.
const MIN_QUERY: u32 = 3;
const LEGACY_MIN_QUERY: u32 = 1;

impl Element {
    /// The element `v` of the block `block_id`.
    pub fn from_value(v: &Value, block_id: Option<String>) -> Self {
        let info = ControlInfo {
            action_id: str_at(v, "action_id"),
            block_id,
            confirm: v.get("confirm").and_then(confirm),
            legacy: None,
            raw: raw(v),
        };
        known(v, info).unwrap_or_else(|| unsupported(v))
    }

    /// The entry `v` of the `actions` of the attachment `attachment_id`.
    pub fn from_legacy(v: &Value, callback_id: Option<String>, attachment_id: i64) -> Self {
        let info = ControlInfo {
            confirm: v.get("confirm").and_then(legacy_confirm),
            legacy: Some(Box::new(LegacyIds {
                callback_id,
                attachment_id,
                id: ts_at(v, "id"),
                name: str_at(v, "name"),
            })),
            raw: raw(v),
            ..ControlInfo::default()
        };
        legacy(v, info).unwrap_or_else(|| unsupported(v))
    }
}

fn raw(v: &Value) -> Option<ElementValue> {
    str_at(v, "url")
        .is_none()
        .then(|| ElementValue(v.to_string()))
}

/// `None` for a type not handled here, or one without what it needs.
fn known(v: &Value, info: ControlInfo) -> Option<Element> {
    let kind = v.get("type").and_then(Value::as_str)?;
    let picker = |info, kind, initial| {
        Element::Picker(PickerElement {
            info,
            kind,
            placeholder: label_at(v, "placeholder"),
            initial: ts_at(v, initial),
        })
    };
    Some(match kind {
        "button" => button(v, info)?,
        "overflow" => Element::Overflow(OverflowElement {
            info,
            options: options(v)?,
        }),
        "datepicker" => picker(info, PickerKind::Date, "initial_date"),
        "timepicker" => picker(info, PickerKind::Time, "initial_time"),
        "datetimepicker" => picker(info, PickerKind::DateTime, "initial_date_time"),
        "checkboxes" => Element::Choices(ChoicesElement {
            info,
            radio: false,
            options: options(v)?,
            initial: options_at(v, "initial_options").unwrap_or_default(),
        }),
        "radio_buttons" => Element::Choices(ChoicesElement {
            info,
            radio: true,
            options: options(v)?,
            initial: v
                .get("initial_option")
                .and_then(option)
                .into_iter()
                .collect(),
        }),
        _ => select(v, kind, info)?,
    })
}

fn button(v: &Value, info: ControlInfo) -> Option<Element> {
    Some(Element::Button(ButtonElement {
        info,
        text: label_at(v, "text")?,
        value: str_at(v, "value").map(ElementValue),
        url: str_at(v, "url"),
        style: str_at(v, "style"),
    }))
}

fn select(v: &Value, kind: &str, info: ControlInfo) -> Option<Element> {
    let (multi, base) = match kind.strip_prefix("multi_") {
        Some(base) => (true, base),
        None => (false, kind),
    };
    let ids = |one: &str, many: &str| {
        Picks::Ids(if multi {
            strs_at(v, many)
        } else {
            str_at(v, one).into_iter().collect()
        })
    };
    let picked = || {
        Picks::Options(if multi {
            options_at(v, "initial_options").unwrap_or_default()
        } else {
            let one = v.get("initial_option").and_then(option);
            one.into_iter().collect()
        })
    };
    let (source, initial) = match base {
        "static_select" => (SelectSource::Static, picked()),
        "external_select" => (external(v, MIN_QUERY), picked()),
        "users_select" => (SelectSource::Users, ids("initial_user", "initial_users")),
        "conversations_select" => (
            SelectSource::Conversations {
                filter: v
                    .get("filter")
                    .filter(|f| f.is_object())
                    .map(|f| ConversationFilter {
                        include: strs_at(f, "include"),
                        exclude_external: bool_at(f, "exclude_external_shared_channels"),
                        exclude_bots: bool_at(f, "exclude_bot_users"),
                    }),
            },
            ids("initial_conversation", "initial_conversations"),
        ),
        "channels_select" => (
            SelectSource::Channels,
            ids("initial_channel", "initial_channels"),
        ),
        _ => return None,
    };
    Some(Element::Select(Box::new(SelectElement {
        info,
        multi,
        max_selected: count(v, "max_selected_items").filter(|_| multi),
        groups: groups(v, &source, "label")?,
        source,
        placeholder: label_at(v, "placeholder"),
        initial,
    })))
}

fn legacy(v: &Value, info: ControlInfo) -> Option<Element> {
    match v.get("type").and_then(Value::as_str)? {
        "button" => button(v, info),
        "select" => {
            let source = match str_at(v, "data_source").as_deref() {
                None | Some("static") => SelectSource::Static,
                Some("external") => external(v, LEGACY_MIN_QUERY),
                Some("users") => SelectSource::Users,
                Some("conversations") => SelectSource::Conversations { filter: None },
                Some("channels") => SelectSource::Channels,
                Some(_) => return None,
            };
            let initial = match source {
                SelectSource::Static | SelectSource::External { .. } => {
                    Picks::Options(options_at(v, "selected_options").unwrap_or_default())
                }
                _ => Picks::Ids(
                    v.get("selected_options")
                        .and_then(Value::as_array)
                        .map(|a| a.iter().filter_map(|o| str_at(o, "value")).collect())
                        .unwrap_or_default(),
                ),
            };
            Some(Element::Select(Box::new(SelectElement {
                info,
                multi: false,
                max_selected: None,
                groups: groups(v, &source, "text")?,
                source,
                placeholder: label_at(v, "text"),
                initial,
            })))
        }
        _ => None,
    }
}

fn external(v: &Value, default: u32) -> SelectSource {
    SelectSource::External {
        min_query_length: count(v, "min_query_length").unwrap_or(default),
    }
}

pub(super) fn count(v: &Value, key: &str) -> Option<u32> {
    int_at(v, key).and_then(|n| u32::try_from(n).ok())
}

/// The options of a static menu; a group's heading is at `heading`. `None` for a static menu
/// without a readable list.
pub(super) fn groups(v: &Value, source: &SelectSource, heading: &str) -> Option<Vec<OptionGroup>> {
    if *source != SelectSource::Static {
        return Some(Vec::new());
    }
    let group = |g: &Value| {
        Some(OptionGroup {
            label: label_at(g, heading),
            options: options(g)?,
        })
    };
    Some(match v.get("option_groups").and_then(Value::as_array) {
        Some(list) => list.iter().filter_map(group).collect(),
        None => vec![OptionGroup {
            label: None,
            options: options(v)?,
        }],
    })
}

/// An element that is only shown.
fn unsupported(v: &Value) -> Element {
    Element::Unsupported {
        label: fallback_label(v),
    }
}

/// An element's own text, its placeholder or its type.
pub(super) fn fallback_label(v: &Value) -> BlockText {
    let of_type = || {
        let words = str_at(v, "type")?.replace('_', " ");
        let mut chars = words.chars();
        Some(chars.next()?.to_uppercase().chain(chars).collect())
    };
    label_at(v, "text")
        .or_else(|| label_at(v, "placeholder"))
        .or_else(|| str_at(v, "alt_text").map(Into::into))
        .or_else(|| of_type().map(|t: String| t.into()))
        .unwrap_or_else(|| "Control".into())
}

/// The text at `key`: a text object, a `rich_text` block as plain text, or a plain string in
/// legacy attachment actions.
pub(super) fn label_at(v: &Value, key: &str) -> Option<BlockText> {
    let label = v.get(key)?;
    if label.get("type").and_then(Value::as_str) == Some("rich_text") {
        let mut text = String::new();
        rich_words(label, &mut text);
        return Some(text).filter(|t| !t.trim().is_empty()).map(Into::into);
    }
    str_at(v, key)
        .map(Into::into)
        .or_else(|| text_object(label))
}

/// Adds the words of a `rich_text` node to `out`, without styles.
fn rich_words(v: &Value, out: &mut String) {
    if let Some(list) = v.get("elements").and_then(Value::as_array) {
        for (i, e) in list.iter().enumerate() {
            if i > 0 && e.get("elements").is_some() {
                out.push(' ');
            }
            rich_words(e, out);
        }
    } else if let Some(text) = str_at(v, "text") {
        out.push_str(&text);
    } else if let Some(name) = str_at(v, "name") {
        out.push_str(&format!(":{name}:"));
    } else if let Some(url) = str_at(v, "url") {
        // A label is stored as it is: the query can hold a file token.
        out.push_str(url.split('?').next().unwrap_or_default());
    } else {
        // Who is meant is not known here.
        match v.get("type").and_then(Value::as_str) {
            Some("user") => out.push_str("@user"),
            Some("usergroup") => out.push_str("@group"),
            Some("channel") => out.push_str("#channel"),
            Some("broadcast") => {
                let range = str_at(v, "range");
                out.push_str(&format!("@{}", range.as_deref().unwrap_or("channel")));
            }
            _ => {}
        }
    }
}

fn options(v: &Value) -> Option<Vec<ElementOption>> {
    options_at(v, "options")
}

fn options_at(v: &Value, key: &str) -> Option<Vec<ElementOption>> {
    let list = v.get(key)?.as_array()?;
    Some(list.iter().filter_map(option).collect())
}

fn option(v: &Value) -> Option<ElementOption> {
    Some(ElementOption {
        text: label_at(v, "text")?,
        description: label_at(v, "description"),
        value: str_at(v, "value").map(ElementValue),
        url: str_at(v, "url"),
        raw: ElementValue(v.to_string()),
    })
}

fn confirm(v: &Value) -> Option<Box<Confirm>> {
    v.is_object().then(|| {
        Box::new(Confirm {
            title: label_at(v, "title").map(|t| t.text),
            text: label_at(v, "text"),
            confirm: label_at(v, "confirm").map(|t| t.text),
            deny: label_at(v, "deny").map(|t| t.text),
            style: str_at(v, "style"),
        })
    })
}

/// A legacy `confirm`: plain strings, and Slack's own button labels when it has none.
fn legacy_confirm(v: &Value) -> Option<Box<Confirm>> {
    v.is_object().then(|| {
        Box::new(Confirm {
            title: str_at(v, "title"),
            text: str_at(v, "text").map(Into::into),
            confirm: str_at(v, "ok_text").or_else(|| Some("Okay".into())),
            deny: str_at(v, "dismiss_text").or_else(|| Some("Cancel".into())),
            style: None,
        })
    })
}
