//! App dialogs (`views.*`), read leniently from JSON. A dialog holds what the user and the app
//! put in it, so `Debug` prints its structure only: no ids, tokens, texts or initial values.

use std::collections::BTreeMap;
use std::fmt;
use std::time::Duration;

use serde_json::Value;

use super::blocks::parse_block;
use super::elements::{count, fallback_label, label_at};
use super::value::{bool_at, int_at, list_at, list_of, need_str, needed, str_at, text_at};
use super::{Block, BlockText, ClientToken, Element, ElementValue, RichTextBlock};
use crate::decode::Read;

/// One dialog, or one of a stack.
#[derive(Clone, PartialEq, Eq)]
pub struct View {
    pub id: String,
    /// The first dialog of the stack.
    pub root_id: Option<String>,
    /// The dialog below this one.
    pub previous_id: Option<String>,
    pub app_id: Option<String>,
    pub bot_id: Option<String>,
    /// The team of the app's bot (`app_installed_team_id`).
    pub app_team_id: Option<String>,
    pub title: Option<BlockText>,
    /// The label of the submit button.
    pub submit: Option<BlockText>,
    /// The label of the cancel button.
    pub close: Option<BlockText>,
    /// Closing this one closes the whole stack.
    pub clear_on_close: bool,
    pub notify_on_close: bool,
    pub submit_disabled: bool,
    pub blocks: Vec<ViewBlock>,
}

/// A block of a dialog, in the order sent.
#[derive(Clone, PartialEq, Eq)]
pub enum ViewBlock {
    Block(Block),
    RichText(RichTextBlock),
    Input(InputBlock),
}

/// A form field.
#[derive(Clone, PartialEq, Eq)]
pub struct InputBlock {
    /// Empty when the app's block has none; `element` is then unsupported.
    pub block_id: String,
    /// The kind of the element when the block has no label.
    pub label: BlockText,
    pub hint: Option<BlockText>,
    /// False: the field must be filled in.
    pub optional: bool,
    /// A use of the element is sent to the app at once, not only with the submit.
    pub dispatch_action: bool,
    pub element: InputElement,
}

#[derive(Clone, PartialEq, Eq)]
pub enum InputElement {
    Text(TextInput),
    /// A menu, picker, checkboxes or radio buttons.
    Control(Element),
    /// Not known here, or without the ids its value is sent under.
    Unsupported,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextInput {
    pub action_id: String,
    pub kind: TextInputKind,
    pub placeholder: Option<BlockText>,
    pub initial: Option<ElementValue>,
    /// When its text goes to the app, in a block with [`InputBlock::dispatch_action`].
    pub dispatch_on: DispatchOn,
}

/// `dispatch_action_config.trigger_actions_on`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DispatchOn {
    pub enter: bool,
    /// Each character entered or removed.
    pub character: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TextInputKind {
    Plain {
        multiline: bool,
        min_length: Option<u32>,
        max_length: Option<u32>,
    },
    /// The limits are decimal numbers, as sent.
    Number {
        decimal: bool,
        min: Option<String>,
        max: Option<String>,
    },
    Email,
    Url,
}

/// A submit of a dialog (`views.submit`).
#[derive(Clone, PartialEq, Eq)]
pub struct ViewSubmit {
    pub view_id: String,
    /// `{"values":{...}}`.
    pub state: ElementValue,
    pub client_token: ClientToken,
}

/// A close of a dialog without a submit (`views.close`).
#[derive(Clone, PartialEq, Eq)]
pub struct ViewClose {
    pub view_id: String,
    /// Set to close the whole stack.
    pub root_id: Option<String>,
    pub client_token: ClientToken,
}

/// What an app does with a submitted dialog.
#[derive(Clone, PartialEq, Eq)]
pub enum SubmitReply {
    /// Close this dialog and show the one below.
    Close,
    /// Close the whole stack.
    Clear,
    Update(Box<View>),
    Push(Box<View>),
    /// Texts by `block_id`: nothing was accepted.
    Errors(BTreeMap<String, String>),
}

/// `view_opened`. A field both the event and its view have is the view's.
#[derive(Clone, PartialEq, Eq)]
pub struct ViewOpened {
    pub view_id: String,
    pub root_id: Option<String>,
    pub previous_id: Option<String>,
    /// Of the call that opened it, from any of the user's clients.
    pub client_token: Option<ClientToken>,
    /// How long after that call it may still open.
    pub timeout: Option<Duration>,
    /// `modal`.
    pub view_type: Option<String>,
    pub title: Option<BlockText>,
    pub submit: Option<BlockText>,
    pub close: Option<BlockText>,
    pub app_id: Option<String>,
    pub app_team_id: Option<String>,
    pub channel: Option<String>,
    /// `None` when the event has none that reads: fetch it by id.
    pub view: Option<View>,
}

/// `view_updated`: the app changed a dialog. Read like [`ViewOpened`].
#[derive(Clone, PartialEq, Eq)]
pub struct ViewUpdated {
    pub view_id: String,
    pub app_id: Option<String>,
    pub app_team_id: Option<String>,
    pub view: Option<View>,
}

impl View {
    /// `None` without an id.
    pub fn from_value(v: &Value) -> Option<Self> {
        Some(Self {
            id: need_str(v, "id")?,
            root_id: str_at(v, "root_view_id"),
            previous_id: str_at(v, "previous_view_id"),
            app_id: str_at(v, "app_id"),
            bot_id: str_at(v, "bot_id"),
            app_team_id: str_at(v, "app_installed_team_id"),
            title: label_at(v, "title"),
            submit: label_at(v, "submit"),
            close: label_at(v, "close"),
            clear_on_close: bool_at(v, "clear_on_close"),
            notify_on_close: bool_at(v, "notify_on_close"),
            submit_disabled: bool_at(v, "submit_disabled"),
            blocks: list_at(v, "blocks").into_iter().map(view_block).collect(),
        })
    }
}

fn view_block(v: &Value) -> ViewBlock {
    match v.get("type").and_then(Value::as_str) {
        Some("rich_text") => {
            RichTextBlock::read(v).map_or(ViewBlock::Block(Block::Other), ViewBlock::RichText)
        }
        Some("input") => ViewBlock::Input(input_block(v)),
        _ => ViewBlock::Block(parse_block(v).unwrap_or(Block::Other)),
    }
}

fn input_block(v: &Value) -> InputBlock {
    let element = v.get("element").unwrap_or(&Value::Null);
    let block_id = str_at(v, "block_id");
    InputBlock {
        label: label_at(v, "label").unwrap_or_else(|| fallback_label(element)),
        hint: label_at(v, "hint"),
        optional: bool_at(v, "optional"),
        dispatch_action: bool_at(v, "dispatch_action"),
        element: block_id
            .as_ref()
            .and_then(|id| input_element(element, id))
            .unwrap_or(InputElement::Unsupported),
        block_id: block_id.unwrap_or_default(),
    }
}

/// `None` for one that is not supported.
fn input_element(v: &Value, block_id: &str) -> Option<InputElement> {
    let action_id = str_at(v, "action_id")?;
    let kind = match v.get("type")?.as_str()? {
        "plain_text_input" => TextInputKind::Plain {
            multiline: bool_at(v, "multiline"),
            min_length: count(v, "min_length"),
            max_length: count(v, "max_length"),
        },
        "number_input" => TextInputKind::Number {
            decimal: bool_at(v, "is_decimal_allowed"),
            min: text_at(v, "min_value"),
            max: text_at(v, "max_value"),
        },
        "email_text_input" => TextInputKind::Email,
        "url_text_input" => TextInputKind::Url,
        _ => {
            return match Element::from_value(v, Some(block_id.to_owned())) {
                e @ (Element::Select(_) | Element::Picker(_) | Element::Choices(_)) => {
                    Some(InputElement::Control(e))
                }
                // The last two hold no value to submit.
                Element::Unsupported { .. } | Element::Button(_) | Element::Overflow(_) => None,
            };
        }
    };
    Some(InputElement::Text(TextInput {
        action_id,
        kind,
        placeholder: label_at(v, "placeholder"),
        initial: text_at(v, "initial_value").map(ElementValue),
        dispatch_on: dispatch_on(v),
    }))
}

/// Enter alone when the app does not say.
fn dispatch_on(v: &Value) -> DispatchOn {
    let triggers = v
        .get("dispatch_action_config")
        .and_then(|c| c.get("trigger_actions_on"))
        .and_then(list_of);
    let on = |name: &str| {
        triggers
            .as_ref()
            .is_some_and(|t| t.iter().any(|v| *v == name))
    };
    DispatchOn {
        enter: triggers.is_none() || on("on_enter_pressed"),
        character: on("on_character_entered"),
    }
}

impl SubmitReply {
    /// The field errors of a reply, whatever its `ok`, `error` and `response_action` say.
    pub(crate) fn errors(reply: &Value) -> Option<Self> {
        let errors: BTreeMap<_, _> = reply
            .get("errors")?
            .as_object()?
            .iter()
            .filter_map(|(block, text)| Some((block.clone(), text.as_str()?.to_owned())))
            .collect();
        (!errors.is_empty()).then_some(Self::Errors(errors))
    }

    /// An `ok` reply without field errors. `None` for an answer not known here, or without the
    /// view it needs.
    pub(crate) fn from_ok(reply: &Value) -> Option<Self> {
        let view = || Some(Box::new(View::from_value(reply.get("view")?)?));
        match reply.get("response_action") {
            None | Some(Value::Null) => Some(Self::Close),
            Some(action) => match action.as_str()? {
                "" => Some(Self::Close),
                "clear" => Some(Self::Clear),
                "update" => Some(Self::Update(view()?)),
                "push" => Some(Self::Push(view()?)),
                _ => None,
            },
        }
    }
}

/// The nested view of an event, and the string at a key of the view, else of the event.
fn event_view(v: &Value) -> (Option<View>, impl Fn(&str) -> Option<String>) {
    let nested = v.get("view").filter(|n| n.is_object());
    let first = move |key: &str| {
        nested
            .and_then(|n| str_at(n, key))
            .or_else(|| str_at(v, key))
    };
    (nested.and_then(View::from_value), first)
}

/// The id of an event's view. One sent flat may have it as `id`.
fn event_view_id(v: &Value, view: Option<&View>) -> Option<String> {
    let id = str_at(v, "view_id")
        .or_else(|| view.map(|view| view.id.clone()))
        .or_else(|| str_at(v, "id"));
    needed(v, "view_id", "text", id)
}

impl ViewOpened {
    pub(crate) fn from_value(v: &Value) -> Option<Self> {
        let (view, first) = event_view(v);
        let label = |of_view: fn(&View) -> &Option<BlockText>, key| {
            view.as_ref()
                .and_then(|view| of_view(view).clone())
                .or_else(|| label_at(v, key))
        };
        Some(Self {
            view_id: event_view_id(v, view.as_ref())?,
            root_id: first("root_view_id"),
            previous_id: first("previous_view_id"),
            client_token: str_at(v, "client_token").map(ClientToken),
            timeout: int_at(v, "timeout_range")
                .and_then(|ms| u64::try_from(ms).ok())
                .map(Duration::from_millis),
            view_type: str_at(v, "view_type"),
            title: label(|view| &view.title, "title"),
            submit: label(|view| &view.submit, "submit"),
            close: label(|view| &view.close, "close"),
            app_id: first("app_id"),
            app_team_id: first("app_installed_team_id"),
            channel: str_at(v, "channel_id"),
            view,
        })
    }
}

impl ViewUpdated {
    pub(crate) fn from_value(v: &Value) -> Option<Self> {
        let (view, first) = event_view(v);
        Some(Self {
            view_id: event_view_id(v, view.as_ref())?,
            app_id: first("app_id"),
            app_team_id: first("app_installed_team_id"),
            view,
        })
    }
}

impl fmt::Debug for View {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("View")
            .field("blocks", &self.blocks)
            .finish_non_exhaustive()
    }
}

impl fmt::Debug for ViewBlock {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Block(_) => f.write_str("Block"),
            Self::RichText(_) => f.write_str("RichText"),
            Self::Input(input) => input.fmt(f),
        }
    }
}

impl fmt::Debug for InputBlock {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("InputBlock")
            .field("optional", &self.optional)
            .field("element", &self.element)
            .finish_non_exhaustive()
    }
}

impl fmt::Debug for InputElement {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Text(_) => "Text",
            Self::Control(_) => "Control",
            Self::Unsupported => "Unsupported",
        })
    }
}

impl fmt::Debug for ViewSubmit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ViewSubmit").finish_non_exhaustive()
    }
}

impl fmt::Debug for ViewClose {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ViewClose")
            .field("all", &self.root_id.is_some())
            .finish_non_exhaustive()
    }
}

/// An app's error text can quote what was typed.
impl fmt::Debug for SubmitReply {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Close => f.write_str("Close"),
            Self::Clear => f.write_str("Clear"),
            Self::Update(view) => f.debug_tuple("Update").field(view).finish(),
            Self::Push(view) => f.debug_tuple("Push").field(view).finish(),
            Self::Errors(errors) => write!(f, "Errors({})", errors.len()),
        }
    }
}

impl fmt::Debug for ViewOpened {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ViewOpened")
            .field("timeout", &self.timeout)
            .field("view", &self.view)
            .finish_non_exhaustive()
    }
}

impl fmt::Debug for ViewUpdated {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ViewUpdated")
            .field("view", &self.view)
            .finish_non_exhaustive()
    }
}
