//! The content of a dialog as records, its fields, and what the user put in them.

use crate::interact::action::state_values;
use crate::interact::carry::carried;
use crate::interact::{Choice, ControlId, ControlKey, Field, Held, Place, TextInput};
use crate::richtext::Doc;
use slack_api::{
    Block, BlockText, DispatchOn, Element, ElementValue, InputBlock, InputElement, Message,
    TextInputKind, View, ViewBlock, ViewOpened,
};
use slack_store::{BlockRecord, BlockTextRecord, ElementRecord};
use std::collections::HashMap;

/// What a dialog shows, as the app sent it.
#[derive(Default)]
pub(super) struct Body {
    pub title: Option<BlockTextRecord>,
    pub submit: Option<BlockTextRecord>,
    pub close: Option<BlockTextRecord>,
    pub bot_id: Option<String>,
    pub app_id: Option<String>,
    pub app_team_id: Option<String>,
    pub clear_on_close: bool,
    pub notify_on_close: bool,
    /// The submit waits for a first input.
    pub submit_disabled: bool,
    pub parts: Vec<Part>,
}

pub(super) enum Part {
    Block(BlockRecord),
    /// As mrkdwn.
    RichText(String),
    Input(Input),
}

/// A form field.
pub(super) struct Input {
    pub block_id: String,
    pub label: BlockTextRecord,
    pub hint: Option<BlockTextRecord>,
    pub optional: bool,
    /// Using it tells the app at once.
    pub dispatch: bool,
    pub kind: InputKind,
}

pub(super) enum InputKind {
    Element(ElementRecord),
    Text {
        input: TextInput,
        limits: TextInputKind,
        /// When the text goes to the app; nothing without [`Input::dispatch`].
        on: DispatchOn,
        placeholder: Option<BlockTextRecord>,
    },
    Unsupported,
}

/// A field by its block and action.
pub(super) type FieldKey = (String, String);
pub(super) type HeldInputs = HashMap<FieldKey, Held>;

impl Body {
    pub(super) fn new(v: View) -> Self {
        Self {
            title: v.title.map(text),
            submit: v.submit.map(text),
            close: v.close.map(text),
            bot_id: v.bot_id,
            app_id: v.app_id,
            app_team_id: v.app_team_id,
            clear_on_close: v.clear_on_close,
            notify_on_close: v.notify_on_close,
            submit_disabled: v.submit_disabled,
            parts: v.blocks.into_iter().map(part).collect(),
        }
    }

    /// What is known of a dialog whose view is still to be fetched.
    pub(super) fn announced(e: &ViewOpened) -> Self {
        let label = |t: &Option<BlockText>| t.clone().map(text);
        Self {
            title: label(&e.title),
            submit: label(&e.submit),
            close: label(&e.close),
            app_id: e.app_id.clone(),
            app_team_id: e.app_team_id.clone(),
            ..Self::default()
        }
    }

    pub(super) fn inputs(&self) -> impl Iterator<Item = &Input> {
        self.parts.iter().filter_map(|p| match p {
            Part::Input(input) => Some(input),
            _ => None,
        })
    }

    /// Everything that takes a choice or a press, with the input block it is in.
    pub(super) fn fields(&self) -> impl Iterator<Item = (FieldKey, Field<'_>, Option<&Input>)> {
        self.parts.iter().flat_map(|p| match p {
            Part::Input(input) => input
                .field()
                .and_then(|f| Some((f.key()?, f, Some(input))))
                .into_iter()
                .collect(),
            Part::Block(b) => elements(b)
                .iter()
                .map(Field::Element)
                .filter_map(|f| Some((f.key()?, f, None)))
                .collect(),
            Part::RichText(_) => Vec::new(),
        })
    }

    pub(super) fn field(&self, key: &FieldKey) -> Option<(Field<'_>, Option<&Input>)> {
        self.fields()
            .find(|(k, ..)| k == key)
            .map(|(_, f, input)| (f, input))
    }

    /// `{"values":{...}}` of every field.
    pub(super) fn state(&self, held: &HeldInputs) -> Option<ElementValue> {
        let fields: Vec<_> = self.fields().collect();
        state_values(fields.iter().map(|(key, f, _)| (*f, held.get(key))))
    }

    /// What of `held`, put in this dialog, still counts in `new`.
    pub(super) fn carry(&self, held: &HeldInputs, new: &Body) -> HeldInputs {
        new.fields()
            .filter_map(|(key, field, _)| {
                let held = held.get(&key)?;
                let kept = match (self.field(&key)?.0, field) {
                    (Field::Element(old), Field::Element(new)) => carried(old, new, held)?,
                    (Field::Text(_), Field::Text(_)) => held.clone(),
                    _ => return None,
                };
                Some((key, kept))
            })
            .collect()
    }
}

impl Input {
    /// `None` for an unsupported one.
    pub(super) fn field(&self) -> Option<Field<'_>> {
        match &self.kind {
            InputKind::Element(e) => Some(Field::Element(e)),
            InputKind::Text { input, .. } => Some(Field::Text(input)),
            InputKind::Unsupported => None,
        }
    }

    /// What is in it now.
    pub(super) fn choice(&self, held: &HeldInputs) -> Option<Choice> {
        let field = self.field()?;
        held.get(&field.key()?)
            .and_then(|h| h.choice.clone())
            .or_else(|| field.initial())
    }
}

impl Field<'_> {
    pub(super) fn key(self) -> Option<FieldKey> {
        match self {
            Field::Text(t) => Some((t.block_id.clone(), t.action_id.clone())),
            Field::Element(e) => {
                let info = e.info()?;
                Some((info.block_id.clone()?, info.action_id.clone()?))
            }
        }
    }

    /// Whether it holds a choice. Buttons and overflow menus only act.
    pub(super) fn stateful(self) -> bool {
        !matches!(
            self,
            Field::Element(
                ElementRecord::Button(_)
                    | ElementRecord::Overflow(_)
                    | ElementRecord::Unsupported { .. }
            )
        )
    }

    /// Whether `held` can stand in it.
    pub(super) fn takes(self, held: &Held) -> bool {
        self.stateful() && state_values([(self, Some(held))]).is_some()
    }
}

/// The dialog and field `id` names.
pub(super) fn split(id: &ControlId) -> Option<(&str, FieldKey)> {
    match (&id.place, &id.key) {
        (Place::View(view), ControlKey::Block { block, action }) => {
            Some((view, (block.clone(), action.clone())))
        }
        _ => None,
    }
}

pub(super) fn control_id(view: &str, (block, action): FieldKey) -> ControlId {
    ControlId {
        place: Place::View(view.to_string()),
        attachment: None,
        key: ControlKey::Block { block, action },
    }
}

/// The controls of a content block.
pub(super) fn elements(b: &BlockRecord) -> &[ElementRecord] {
    match b {
        BlockRecord::Actions { elements } => elements,
        BlockRecord::Section { accessory, .. } => accessory.as_slice(),
        _ => &[],
    }
}

fn text(t: BlockText) -> BlockTextRecord {
    BlockTextRecord {
        text: t.text,
        mrkdwn: t.mrkdwn,
        emoji: t.emoji,
    }
}

/// `b` as the record a message with it would keep, without file tokens.
fn record(b: Block) -> BlockRecord {
    let message = Message {
        blocks: Some(vec![b]),
        ..Message::default()
    };
    crate::sync::records("", vec![message])
        .pop()
        .and_then(|mut m| m.blocks.pop())
        .unwrap_or(BlockRecord::Other)
}

fn part(b: ViewBlock) -> Part {
    match b {
        ViewBlock::Block(b) => Part::Block(record(b)),
        ViewBlock::RichText(b) => Part::RichText(Doc::from_blocks(&[b]).to_mrkdwn()),
        ViewBlock::Input(b) => Part::Input(input(b)),
    }
}

fn input(b: InputBlock) -> Input {
    let kind = match b.element {
        InputElement::Text(t) => InputKind::Text {
            input: TextInput {
                wire_type: match t.kind {
                    TextInputKind::Plain { .. } => "plain_text_input",
                    TextInputKind::Number { .. } => "number_input",
                    TextInputKind::Email => "email_text_input",
                    TextInputKind::Url => "url_text_input",
                },
                block_id: b.block_id.clone(),
                action_id: t.action_id,
                initial: t.initial,
            },
            limits: t.kind,
            on: t.dispatch_on,
            placeholder: t.placeholder.map(text),
        },
        InputElement::Control(e) => element(e).map_or(InputKind::Unsupported, InputKind::Element),
        InputElement::Unsupported => InputKind::Unsupported,
    };
    Input {
        block_id: b.block_id,
        label: text(b.label),
        hint: b.hint.map(text),
        optional: b.optional,
        dispatch: b.dispatch_action,
        kind,
    }
}

fn element(e: Element) -> Option<ElementRecord> {
    match record(Block::Actions { elements: vec![e] }) {
        BlockRecord::Actions { mut elements } => elements.pop(),
        _ => None,
    }
}
