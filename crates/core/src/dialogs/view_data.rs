//! The top dialog, ready to draw.

use super::input::{Input, InputKind, Part, control_id};
use super::stack::Dialog;
use super::validate::{BLOCKED, UNSUPPORTED, blocked, filled};
use crate::interact::control::Kind;
use crate::interact::control::{Control, control};
use crate::interact::uses::Controls;
use crate::interact::{Choice, ControlId, Place, elements};
use crate::media::MediaKey;
use crate::mrkdwn::{NameLookup, Span, parse_mrkdwn};
use crate::rows::content::{BlockRow, block_rows, label, media_key};
use chrono_tz::Tz;
use slack_api::{Bot, TextInputKind};
use slack_store::{BlockRecord, BlockTextRecord, ElementRecord};
use std::fmt;

/// What is typed in a text field. Never logged.
#[derive(Clone, PartialEq, Eq)]
pub struct Typed(pub String);

impl fmt::Debug for Typed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("<redacted>")
    }
}

impl<T: Into<String>> From<T> for Typed {
    fn from(s: T) -> Self {
        Self(s.into())
    }
}

#[derive(Clone, PartialEq)]
pub struct DialogView {
    /// The same for as long as this dialog is open.
    pub key: u64,
    /// Changes when the app replaces what is in it.
    pub rev: u64,
    /// Changes when what replaces it has none of the fields before: a new step.
    pub step: u64,
    /// Counts the submits that have their outcome: refused, answered or failed.
    pub answered: u64,
    pub title: String,
    /// The label of the submit button. `None`: there is none.
    pub submit: Option<String>,
    pub submit_enabled: bool,
    /// The label of the close button.
    pub close: String,
    /// `None` until the name of the app is known.
    pub app: Option<DialogApp>,
    pub rows: Vec<DialogRow>,
    /// Shown on top: errors that belong to no field, and why the form cannot be sent.
    pub error: Option<String>,
    /// The first field with an error, to focus after a refused submit.
    pub first_error: Option<ControlId>,
    pub phase: Phase,
    /// 1 for a lone dialog, one more for each below it.
    pub depth: usize,
}

#[derive(Clone, PartialEq, Eq)]
pub enum Phase {
    /// Its content is still to come.
    Loading,
    Ready,
    /// Every field and the submit are off, closing is not.
    Submitting,
    /// The last submit, or loading, failed. The text says how.
    Failed(String),
}

/// The app behind a dialog.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DialogApp {
    pub name: String,
    pub icon: Option<MediaKey>,
}

#[derive(Clone, PartialEq)]
pub enum DialogRow {
    Block(BlockRow),
    /// A section with a control at its right. The section's own `accessory` is empty.
    Section {
        section: BlockRow,
        accessory: Box<Control>,
    },
    Controls(Vec<Control>),
    Text(Vec<Span>),
    Input(Box<InputRow>),
}

/// A form field.
#[derive(Clone, PartialEq)]
pub struct InputRow {
    pub label: String,
    /// "(optional)", after the label.
    pub mark: Option<&'static str>,
    pub hint: Option<String>,
    pub error: Option<String>,
    /// It can be emptied with [`Choice::Cleared`].
    pub can_clear: bool,
    /// Each choice goes to the app at once, so an arrow must not make one.
    pub reports: bool,
    pub field: InputField,
}

#[derive(Clone, PartialEq)]
pub enum InputField {
    Text(TextField),
    Control(Box<Control>),
    /// The text to show in its place.
    Unsupported(&'static str),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextKind {
    Plain { multiline: bool },
    Number,
    Email,
    Url,
}

#[derive(Clone, PartialEq, Eq)]
pub struct TextField {
    pub id: ControlId,
    pub kind: TextKind,
    pub value: String,
    /// The count of the last [`crate::Command::SetDialogText`] taken.
    pub taken: u64,
    pub placeholder: Option<String>,
    /// Enter sends the text to the app at once ([`crate::Command::EnterDialogText`]).
    pub enter_sends: bool,
    pub enabled: bool,
}

impl InputRow {
    /// What a screen reader calls its box: the field, then what the box shows and what is
    /// wrong with it.
    pub fn spoken(&self) -> String {
        let shown = match &self.field {
            InputField::Control(c) => Some(c.shown()),
            _ => None,
        };
        let parts = [
            Some(self.label.clone()),
            self.mark.map(String::from),
            shown,
            self.error.clone(),
        ];
        parts.into_iter().flatten().collect::<Vec<_>>().join(", ")
    }
}

impl DialogApp {
    pub(super) fn new(bot: &Bot) -> Self {
        Self {
            name: bot.name.clone().unwrap_or_else(|| "App".into()),
            icon: bot.image.as_deref().and_then(media_key),
        }
    }
}

pub(super) fn view(
    d: &Dialog,
    app: Option<&DialogApp>,
    depth: usize,
    names: &impl NameLookup,
    tz: Tz,
) -> DialogView {
    let text = |t: &Option<BlockTextRecord>| t.as_ref().map(|t| label(t, names));
    // Nothing to send for a form that never came.
    let lost = !d.loaded && matches!(d.phase, Phase::Failed(_));
    let submit =
        (d.has_submit() && !lost).then(|| text(&d.body.submit).unwrap_or_else(|| "Submit".into()));
    let of_field = |block: &String| d.body.inputs().any(|i| i.block_id == *block);
    let mut top: Vec<&str> = d
        .errors
        .iter()
        .filter(|(block, _)| !of_field(block))
        .map(|(_, text)| text.as_str())
        .collect();
    if blocked(&d.body) {
        top.push(BLOCKED);
    }
    DialogView {
        key: d.key,
        rev: d.rev,
        step: d.step,
        answered: d.answered,
        title: text(&d.body.title)
            .or_else(|| app.map(|a| a.name.clone()))
            .unwrap_or_else(|| "App".into()),
        close: text(&d.body.close).unwrap_or_else(|| {
            match submit {
                Some(_) => "Cancel",
                None => "Close",
            }
            .into()
        }),
        submit,
        submit_enabled: d.submit_enabled(),
        app: app.cloned(),
        rows: d
            .body
            .parts
            .iter()
            .flat_map(|p| match p {
                // One block, several rows.
                Part::Block(BlockRecord::Markdown(text)) => (crate::markdown::rows(text, names))
                    .into_iter()
                    .map(DialogRow::Block)
                    .collect(),
                p => Vec::from_iter(row(d, p, names, tz)),
            })
            .collect(),
        error: (!top.is_empty()).then(|| top.join("\n")),
        first_error: d.first_error(),
        phase: d.phase.clone(),
        depth,
    }
}

fn row(d: &Dialog, part: &Part, names: &impl NameLookup, tz: Tz) -> Option<DialogRow> {
    let content = |b: &BlockRecord| {
        block_rows(std::slice::from_ref(b), names, &Controls::shown(tz), None).pop()
    };
    match part {
        Part::RichText(t) => Some(DialogRow::Text(parse_mrkdwn(t, names))),
        Part::Input(i) => Some(DialogRow::Input(Box::new(input_row(d, i, names, tz)))),
        Part::Block(b) => {
            let mut controls: Vec<Control> = elements(b)
                .iter()
                .enumerate()
                .map(|(i, e)| drawn(d, e, i, names, tz))
                .collect();
            match b {
                BlockRecord::Section {
                    accessory: Some(_), ..
                } => {
                    let mut b = b.clone();
                    if let BlockRecord::Section { accessory, .. } = &mut b {
                        *accessory = None;
                    }
                    Some(match content(&b) {
                        Some(section) => DialogRow::Section {
                            section,
                            accessory: Box::new(controls.pop()?),
                        },
                        None => DialogRow::Controls(controls),
                    })
                }
                BlockRecord::Actions { .. } => Some(DialogRow::Controls(controls)),
                _ => content(b).map(DialogRow::Block),
            }
        }
    }
}

/// `e`, at `index` in its block, with what is in it now.
fn drawn(d: &Dialog, e: &ElementRecord, index: usize, names: &impl NameLookup, tz: Tz) -> Control {
    let id = ControlId::new(Place::View(d.id.clone()), None, e, index);
    let key = crate::interact::Field::Element(e).key();
    let held = key.as_ref().and_then(|k| d.held.get(k));
    let waits = key.as_ref().is_some_and(|k| d.busy.contains_key(k));
    control(
        id,
        e,
        held,
        waits || d.phase == Phase::Submitting,
        names,
        tz,
    )
}

fn input_row(d: &Dialog, i: &Input, names: &impl NameLookup, tz: Tz) -> InputRow {
    let choice = i.choice(&d.held);
    let field = match &i.kind {
        InputKind::Element(e) => {
            let mut c = drawn(d, e, 0, names, tz);
            if matches!(c.kind, Kind::Checkboxes | Kind::Radios) {
                c.label = label(&i.label, names);
            }
            InputField::Control(Box::new(c))
        }
        InputKind::Unsupported => InputField::Unsupported(UNSUPPORTED),
        InputKind::Text {
            input,
            limits,
            on,
            placeholder,
        } => InputField::Text(TextField {
            id: control_id(&d.id, (input.block_id.clone(), input.action_id.clone())),
            kind: match limits {
                TextInputKind::Plain { multiline, .. } => TextKind::Plain {
                    multiline: *multiline,
                },
                TextInputKind::Number { .. } => TextKind::Number,
                TextInputKind::Email => TextKind::Email,
                TextInputKind::Url => TextKind::Url,
            },
            value: match &choice {
                Some(Choice::Text(t)) => t.clone(),
                _ => String::new(),
            },
            taken: i
                .field()
                .and_then(|f| d.taken.get(&f.key()?).copied())
                .unwrap_or_default(),
            placeholder: placeholder.as_ref().map(|p| label(p, names)),
            enter_sends: i.dispatch && on.enter,
            enabled: d.phase != Phase::Submitting,
        }),
    };
    InputRow {
        label: label(&i.label, names),
        mark: i.optional.then_some("(optional)"),
        hint: i.hint.as_ref().map(|h| label(h, names)),
        error: d.errors.get(&i.block_id).cloned(),
        can_clear: i.optional && d.phase != Phase::Submitting && filled(choice.as_ref()) > 0,
        reports: i.dispatch,
        field,
    }
}

/// Structure only, as for all of a dialog: no ids, texts or input.
impl fmt::Debug for DialogView {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DialogView")
            .field("rows", &self.rows)
            .field("phase", &self.phase)
            .field("depth", &self.depth)
            .finish_non_exhaustive()
    }
}

impl fmt::Debug for Phase {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Loading => "Loading",
            Self::Ready => "Ready",
            Self::Submitting => "Submitting",
            Self::Failed(_) => "Failed",
        })
    }
}

impl fmt::Debug for DialogRow {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Block(_) => f.write_str("Block"),
            Self::Section { .. } => f.write_str("Section"),
            Self::Controls(list) => write!(f, "Controls({})", list.len()),
            Self::Text(_) => f.write_str("Text"),
            Self::Input(input) => input.fmt(f),
        }
    }
}

impl fmt::Debug for InputRow {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("InputRow")
            .field("field", &self.field)
            .field("error", &self.error.is_some())
            .finish_non_exhaustive()
    }
}

impl fmt::Debug for InputField {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Text(field) => field.fmt(f),
            Self::Control(c) => write!(f, "{:?}", c.kind),
            Self::Unsupported(_) => f.write_str("Unsupported"),
        }
    }
}

impl fmt::Debug for TextField {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TextField")
            .field("kind", &self.kind)
            .finish_non_exhaustive()
    }
}
