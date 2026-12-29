//! A dialog opened by keyboard gives the focus back to its control, here for all dialogs. One
//! opened by mouse, or whose control is gone, leaves it where its own close put it: the message
//! box. Run by `poll`, which sees each open and close.

use super::{Pane, Slot, State};
use rune::Tx;

/// How many frames the control under a closed dialog is waited for.
const INERT_FRAMES: u8 = 8;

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
            || self.title_menu_open()
            || self.day_calendar_open()
            || self.search.controls.is_open()
            || self.files_picker_open();
        let dialog = self.modal_open() && !popover;
        // A large view that stepped goes to the picture it shows.
        if self.stepping() {
            self.frame.opener.at = None;
        }
        if dialog {
            if !std::mem::replace(&mut self.frame.opener.open, true) && !tx.focus_visible() {
                self.frame.opener.at = None;
            }
            return;
        }
        if popover {
            return;
        }
        if !std::mem::take(&mut self.frame.opener.open) {
            let at = match tx.focused() {
                // A composer or an edit box has its own way back.
                Some(k) => (!k.ends_with("-input")).then(|| At::Control(k.to_string())),
                None => self
                    .focused(self.pane(Slot::Channel))
                    .map(|(pane, ts)| At::Message(pane, ts.to_string())),
            };
            let at = at.filter(|_| tx.focus_visible());
            self.frame.opener.at = at.map(|at| (at, self.view.selected.clone()));
            return;
        }
        // Not once the dialog took you to another conversation, or signed you out.
        let Some((at, selected)) = self.frame.opener.at.take() else {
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
            At::Control(key) => self.focus_back(key, selected, INERT_FRAMES, tx),
        }
    }

    /// What the open dialog does takes the control `gone` away: the focus goes to `instead`.
    pub(super) fn dialog_takes(&mut self, gone: &str, instead: &str) {
        if let Some((At::Control(key), _)) = &mut self.frame.opener.at
            && key == gone
        {
            *key = instead.to_string();
        }
    }

    /// Focuses the control `key`, else the message box: a button left disabled, such as Send
    /// once its box is empty, takes no focus. Read off a later frame: the last one still has the
    /// dialog, and all under it is inert there, for up to `frames` of them.
    fn focus_back(&mut self, key: String, selected: Option<String>, frames: u8, tx: &mut Tx) {
        tx.read_elements(move |s: &mut State, elements, tx| {
            // By now another conversation or dialog may be there.
            if s.view.selected != selected || s.modal_open() {
                return;
            }
            let mut all = elements.iter();
            let found = all.find(|e| !e.exiting && e.key.as_deref() == Some(key.as_str()));
            let Some(e) = found else {
                return;
            };
            if e.inert && frames > 0 {
                return s.focus_back(key, selected, frames - 1, tx);
            }
            if e.focusable && !e.disabled && !e.inert {
                s.blur_boxes();
                tx.focus(key, true);
            } else if let Some(card) = s
                .boxed_card(s.pane(Slot::Channel))
                .filter(|_| key.starts_with(Slot::Card(0).prefix()))
            {
                s.focus_composer(card);
            } else if key.starts_with(Slot::Thread.prefix()) {
                s.focus_composer(s.pane(Slot::Thread));
            } else {
                s.focus_composer(s.pane(Slot::Channel));
            }
        });
    }

    /// Or the box or bar a dialog's close chose would take the focus again.
    fn blur_boxes(&mut self) {
        self.open.bar_ask = None;
        for c in self.composers.values_mut() {
            c.focused = false;
        }
    }
}
