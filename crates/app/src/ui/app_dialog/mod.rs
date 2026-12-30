//! What the UI keeps of the dialog an app opens: the text being edited and the focus. Core
//! decides everything that is in it ([`DialogView`]); [`frame`] and [`fields`] draw it. It shows
//! and goes like every modal.

mod fields;
mod frame;

pub(super) use frame::view;

/// Whether `next`'s dialog still has the control drawn at `anchor`, unchanged and usable: what
/// it opened goes with it.
pub(super) fn stands(next: &ViewState, anchor: &str, stamp: Option<Stamp>) -> bool {
    let Some(d) = next.dialog.as_deref() else {
        return false;
    };
    let mut controls = d.rows.iter().flat_map(|row| match row {
        DialogRow::Controls(list) => list.as_slice(),
        DialogRow::Section { accessory, .. } => std::slice::from_ref(&**accessory),
        DialogRow::Input(input) => match &input.field {
            InputField::Control(c) => std::slice::from_ref(&**c),
            _ => &[],
        },
        DialogRow::Block(_) | DialogRow::Text(_) => &[],
    });
    controls.any(|c| {
        c.enabled
            && c.stamp == stamp
            && c.id.as_ref().is_some_and(|id| element_key(d, id) == anchor)
    })
}

use super::edit_flow::Return;
use super::motion::Motion;
use super::{Slot, State};
use rune::{TextEdit, Tx};
use slack_core::dialogs::echo::Echo;
use slack_core::dialogs::view_data::{DialogRow, DialogView, InputField, Phase};
use slack_core::interact::control::{Control, Kind};
use slack_core::interact::{Choice, ControlId, ControlKey, Stamp};
use slack_core::{Command, ViewState};
use std::collections::HashMap;

/// The dialog's state, per workspace.
#[derive(Default)]
pub(super) struct DialogUi {
    /// The dialog the fields belong to.
    key: Option<u64>,
    fields: HashMap<ControlId, Field>,
    /// The field that had the focus before the first dialog: it gets it back.
    from: Option<Return>,
    /// The focus still to be placed.
    focus: Option<Want>,
    /// Numbers the texts sent ([`Echo`]).
    count: u64,
}

#[derive(Clone)]
enum Want {
    /// On the first field, once the content is there and takes input.
    Open,
    /// Where the outcome of a submit puts it. The rest is the view it was sent from, and
    /// the text field that had the focus.
    Answer {
        answered: u64,
        rev: u64,
        step: u64,
        from: Option<ControlId>,
    },
}

/// One text field.
struct Field {
    edit: TextEdit,
    echo: Echo,
}

impl Field {
    fn new(value: &str) -> Self {
        Self {
            edit: edit_of(value),
            echo: Echo::new(value),
        }
    }
}

fn edit_of(value: &str) -> TextEdit {
    let mut e = TextEdit::new(value.to_string());
    e.set_caret(e.text.len());
    e
}

/// The element key of the field or control `id`: by its block and action, never its place.
fn element_key(d: &DialogView, id: &ControlId) -> String {
    match &id.key {
        ControlKey::Block { block, action } => format!("app-dialog-{}-{block}-{action}", d.key),
        other => format!("app-dialog-{}-{other:?}", d.key),
    }
}

/// What the body shows: another one fades through (a late load, an update). Each dialog of a
/// stack swaps as a whole.
fn content_id(d: &DialogView) -> String {
    let loading = d.phase == Phase::Loading && d.rows.is_empty();
    format!("app-dialog-content-{}-{loading}-{}", d.key, d.rev)
}

/// What in the dialog eases when it changes: its content and its error lines.
fn moving(d: &DialogView) -> (String, Vec<String>) {
    let errors = d.rows.iter().filter_map(|row| match row {
        DialogRow::Input(input) => input.error.clone(),
        _ => None,
    });
    let failed = match &d.phase {
        Phase::Failed(why) => Some(why.clone()),
        _ => None,
    };
    let errors = errors.chain(d.error.clone()).chain(failed).collect();
    (content_id(d), errors)
}

/// The field to focus: the element that takes the focus, and the one that holds the field and
/// its error. With `id`, that field's.
fn field_target(d: &DialogView, id: Option<&ControlId>) -> Option<(String, String)> {
    d.rows.iter().find_map(|row| {
        let DialogRow::Input(input) = row else {
            return None;
        };
        let (found, key, focus) = match &input.field {
            InputField::Text(f) if f.enabled => {
                let key = element_key(d, &f.id);
                (&f.id, key.clone(), key)
            }
            InputField::Control(c) if c.enabled => {
                let found = c.id.as_ref()?;
                let key = element_key(d, found);
                let focus = match c.kind {
                    Kind::Checkboxes | Kind::Radios => {
                        let mut options = c.groups.iter().flat_map(|g| &g.options);
                        let chosen = options.position(|o| c.is_chosen(o.key));
                        format!("{key}-option-{}", chosen.unwrap_or(0))
                    }
                    _ => key.clone(),
                };
                (found, key, focus)
            }
            _ => return None,
        };
        id.is_none_or(|id| id == found)
            .then(|| (focus, format!("{key}-field")))
    })
}

impl State {
    /// A new view, before it replaces the old one. A dialog that comes or goes takes the menus
    /// and popovers with it. Gives the focus to restore once the last one is gone.
    pub(super) fn dialog_view_taken(&mut self, next: &ViewState) -> Option<Return> {
        let new = next.dialog.as_deref();
        let key = new.map(|d| d.key);
        if key != self.app_dialog.key {
            if self.app_dialog.key.is_none() {
                self.come_forward();
                // It goes over a modal that is open, which stays.
                let from = self.begin_modal_unless(false);
                self.app_dialog.from =
                    Some(from.unwrap_or(Return::Composer(self.pane(Slot::Channel))));
                self.open.pins_open = None;
                self.close_profile_from(false);
                self.close_day_calendar(self.pane(Slot::Channel));
                self.rail_menu = None;
                self.recent_open = false;
            } else {
                self.drop_app_popups();
                self.menu = None;
            }
            self.app_dialog.fields.clear();
            self.app_dialog.key = key;
            self.app_dialog.focus = key.map(|_| Want::Open);
        }
        let Some(new) = new else {
            return self.app_dialog.from.take();
        };
        let before = self.view.dialog.as_deref().filter(|d| d.key == new.key);
        let answered = before.is_some_and(|d| d.answered != new.answered);
        let mut refused = Vec::new();
        for row in &new.rows {
            let DialogRow::Input(input) = row else {
                continue;
            };
            let InputField::Text(f) = &input.field else {
                continue;
            };
            let field = self
                .app_dialog
                .fields
                .entry(f.id.clone())
                .or_insert_with(|| Field::new(&f.value));
            if let Some(value) = field.echo.take(f, &field.edit.text) {
                field.edit = edit_of(value);
            }
            // Core takes no text during a submit: what was typed then goes again.
            if let Some(count) = field.echo.again(f).filter(|_| answered) {
                refused.push((f.id.clone(), field.edit.text.clone(), count));
            }
        }
        for (id, text, count) in refused {
            let text = text.into();
            self.command(Command::SetDialogText { id, text, count });
        }
        None
    }

    /// Places the focus a dialog asked for. Called once a new view is taken, and at a switch
    /// to its workspace: what it asked for while hidden must not wait for the next view.
    /// Whether it did so for the outcome of a submit.
    pub(crate) fn dialog_focus(&mut self, tx: &mut Tx) -> bool {
        let (Some(want), Some(d)) = (&self.app_dialog.focus, self.view.dialog.as_deref()) else {
            return false;
        };
        let (target, reveal) = match want {
            Want::Open if d.phase == Phase::Loading && d.rows.is_empty() => return false,
            // Nothing takes text during a submit: the first field waits for the answer.
            Want::Open if d.phase == Phase::Submitting => return false,
            Want::Open => (field_target(d, d.first_error.as_ref()), true),
            Want::Answer { answered, .. } if *answered == d.answered => return false,
            Want::Answer {
                rev, step, from, ..
            } => {
                let replaced = *rev != d.rev;
                let wrong = d.first_error.as_ref();
                let wrong = wrong.and_then(|id| field_target(d, Some(id)));
                // Rune applies the offset last: it would undo the scroll to the error.
                if replaced && *step != d.step && wrong.is_none() {
                    tx.scroll_to_instant(format!("app-dialog-body-{}", d.key), 0.0, 0.0);
                }
                match wrong {
                    Some(wrong) => (Some(wrong), true),
                    // The app replaced the form: the same field if it is still there.
                    None if replaced => {
                        let same = from.as_ref().and_then(|id| field_target(d, Some(id)));
                        (same.or_else(|| field_target(d, None)), false)
                    }
                    None => (None, false),
                }
            }
        };
        let answered = matches!(want, Want::Answer { .. });
        self.app_dialog.focus = None;
        if let Some((focus, field)) = target {
            if reveal {
                tx.scroll_into_view(field);
            }
            tx.focus(focus, true);
        }
        answered
    }

    /// Whether the commit of a wake-up that took a new view must ask to animate: the dialog's
    /// content or an error changed. What lands while the dialog is appearing comes in with it.
    /// An update keeps the focus on the text field that had it, unless it answered a submit
    /// and the focus is `placed`.
    pub(super) fn dialog_moved(&mut self, before: &ViewState, placed: bool, tx: &mut Tx) -> bool {
        let Some(d) = self.view.dialog.as_deref() else {
            return false;
        };
        let Some(was) = before.dialog.as_deref() else {
            self.list_opened = tx.clock();
            return false;
        };
        if was.key == d.key && content_id(was) != content_id(d) && !placed {
            let mut fields = self.app_dialog.fields.iter();
            if let Some((id, _)) = fields.find(|(_, f)| f.edit.focused) {
                tx.focus(element_key(d, id), true);
            }
        }
        moving(was) != moving(d) && tx.clock() - self.list_opened >= Motion::MEDIUM.as_secs_f64()
    }

    fn dialog_typed(&mut self, id: &ControlId) {
        let ui = &mut self.app_dialog;
        let Some(f) = ui.fields.get_mut(id) else {
            return;
        };
        let text = f.edit.text.clone();
        ui.count += 1;
        let count = ui.count;
        f.echo.sent(count);
        self.command(Command::SetDialogText {
            id: id.clone(),
            text: text.into(),
            count,
        });
    }

    fn dialog_submit(&mut self) {
        let Some(d) = self.view.dialog.as_deref().filter(|d| d.submit_enabled) else {
            return;
        };
        let key = d.key;
        let mut fields = self.app_dialog.fields.iter();
        self.app_dialog.focus = Some(Want::Answer {
            answered: d.answered,
            rev: d.rev,
            step: d.step,
            from: fields
                .find(|(_, f)| f.edit.focused)
                .map(|(id, _)| id.clone()),
        });
        self.command(Command::SubmitDialog { key });
    }

    /// Empties the optional field drawn at `anchor`; `focus` takes the focus its button had.
    fn dialog_clear(&mut self, anchor: &str, focus: &str, c: &Control, tx: &mut Tx) {
        self.use_control(None, anchor, c, Choice::Cleared);
        tx.focus(focus.to_string(), true);
    }

    fn dialog_close(&mut self, key: u64, all: bool) {
        self.command(Command::CloseDialog { key, all });
    }

    /// What a wake-up asks after `before`. For tests that publish a view themselves.
    #[cfg(feature = "test-support")]
    pub fn dialog_moved_from(&mut self, before: &ViewState, tx: &mut Tx) -> bool {
        let placed = self.dialog_focus(tx);
        self.dialog_moved(before, placed, tx)
    }

    /// The text and caret of the open dialog's text field in block `block`.
    #[cfg(feature = "test-support")]
    pub fn dialog_field(&self, block: &str) -> Option<(&str, usize)> {
        let mut fields = self.app_dialog.fields.iter();
        let (_, f) = fields
            .find(|(id, _)| matches!(&id.key, ControlKey::Block { block: b, .. } if b == block))?;
        Some((f.edit.text.as_str(), f.edit.focus))
    }
}
