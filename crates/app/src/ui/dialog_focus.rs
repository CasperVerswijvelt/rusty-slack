//! A dialog opened by keyboard gives the focus back to its control, here for all dialogs. One
//! opened by mouse, or whose control is gone, leaves it where its own close put it: the message
//! box. Run by `poll`, which sees each open and close.

use super::{Pane, State};
use rune::Tx;

/// What the keyboard can be on.
enum At {
    Control(String),
    /// A focused message, which is no element.
    Message(Pane, String),
}

/// What opened the dialog that is open, or would open the next one.
#[derive(Default)]
pub(super) struct Opener {
    /// Where the keyboard is, and the conversation shown then.
    at: Option<(At, Option<String>)>,
    open: bool,
}

impl State {
    pub(super) fn poll_dialog_focus(&mut self, tx: &mut Tx) {
        // These count as modals too, and each hands the focus back itself.
        let popover = self.menu.is_some()
            || self.picker.is_some()
            || self.rail_menu.is_some()
            || self.recent_open
            || self.day_calendar_open()
            || self.search.controls.is_open()
            || self.files_picker_open();
        let dialog = self.modal_open() && !popover;
        // A large view that stepped goes to the picture it shows.
        if self.stepping() {
            self.opener.at = None;
        }
        if dialog {
            if !std::mem::replace(&mut self.opener.open, true) && !tx.focus_visible() {
                self.opener.at = None;
            }
            return;
        }
        if popover {
            return;
        }
        if !std::mem::take(&mut self.opener.open) {
            let at = match tx.focused() {
                // A composer or an edit box has its own way back.
                Some(k) => (!k.ends_with("-input")).then(|| At::Control(k.to_string())),
                None => self
                    .focused()
                    .map(|(pane, ts)| At::Message(pane, ts.to_string())),
            };
            let at = at.filter(|_| tx.focus_visible());
            self.opener.at = at.map(|at| (at, self.view.selected.clone()));
            return;
        }
        // Not once the dialog took you to another conversation, or signed you out.
        let Some((at, selected)) = self.opener.at.take() else {
            return;
        };
        if self.shows_signin() || selected != self.view.selected {
            return;
        }
        match at {
            At::Message(pane, ts) => {
                if self.message_in(pane, &ts).is_some() {
                    self.blur_boxes();
                    self.focus_message(pane, &ts, tx);
                }
            }
            At::Control(key) => tx.read_elements(move |s: &mut State, elements, tx| {
                let mut all = elements.iter();
                if all.any(|e| !e.exiting && e.key.as_deref() == Some(key.as_str())) {
                    s.blur_boxes();
                    tx.focus(key, true);
                }
            }),
        }
    }

    /// Or the box a dialog's close chose would take the focus again.
    fn blur_boxes(&mut self) {
        for c in self.composers.values_mut() {
            c.focused = false;
        }
    }
}
