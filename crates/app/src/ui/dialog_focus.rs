//! A dialog opened by keyboard gives the focus back to its control, here for all dialogs. One
//! opened by mouse, or whose control is gone, leaves it where its own close put it: the message
//! box. Run by `poll`, which sees each open and close. A dialog that a conversation window
//! opened here goes back there as it closes ([`CameFrom`]).

use super::{Pane, Slot, State, WinId};
use rune::Tx;

/// How many frames the control under a closed dialog is waited for.
const INERT_FRAMES: u8 = 8;

/// Seconds a dialog is waited for after a window handed something over: core opens some.
const DIALOG_WAIT: f64 = 5.0;

/// What the keyboard can be on.
#[derive(Clone)]
pub(super) enum At {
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
    /// The main window's: the conversation window it was sent here from.
    came: Option<Came>,
    /// A conversation window's: it is in front again, and this is where it was.
    back: Option<CameFrom>,
}

/// A conversation window and where the person was in it.
#[derive(Clone)]
pub(super) struct CameFrom {
    window: WinId,
    on: Option<At>,
    /// The message box that takes the focus when `on` is `None`.
    slot: Slot,
}

struct Came {
    from: CameFrom,
    /// The dialogs open before what was handed over was done.
    before: u64,
    /// The frame clock by which a new one has to be there.
    until: Option<f64>,
    /// The main window as the dialog opened: one that leads elsewhere stays.
    place: Option<Place>,
}

#[derive(PartialEq)]
struct Place {
    team: String,
    selected: Option<String>,
    view: Option<slack_core::ViewKind>,
    profile: bool,
}

impl State {
    /// The conversation window that is about to send the person to the main one.
    pub(super) fn coming_from(&self) -> Option<CameFrom> {
        let at = |o: &Opener| o.at.as_ref().map(|(at, _)| at.clone());
        if !self.in_main() {
            let thread = self.composer_of(self.pane(Slot::Thread));
            return Some(CameFrom {
                window: self.win_id(),
                on: at(&self.frame.opener),
                slot: match thread.is_some_and(|c| c.focused) {
                    true => Slot::Thread,
                    false => Slot::Channel,
                },
            });
        }
        // Core opened it: the window in front asked.
        let window = self.front.filter(|_| self.asked_beside())?;
        Some(CameFrom {
            window,
            on: at(&self.win_ui(window).frame.opener),
            slot: Slot::Channel,
        })
    }

    /// In the main window, before what was handed over is done.
    pub(super) fn came_from(&mut self, from: Option<CameFrom>) {
        let before = self.modal_kinds();
        self.frame.opener.came = from.map(|from| Came {
            from,
            before,
            until: None,
            place: None,
        });
    }

    fn place(&self) -> Place {
        Place {
            team: self.view.team_id.clone(),
            selected: self.view.selected.clone(),
            view: self.view_kind(),
            profile: self.view.full_profile.is_some(),
        }
    }

    /// The main window's part of the way back. True when a window was sent its focus.
    fn poll_came(&mut self, dialog: bool, tx: &mut Tx) -> bool {
        let Some(mut came) = self.frame.opener.came.take() else {
            return false;
        };
        if came.place.is_none() {
            if dialog && self.modal_kinds() & !came.before != 0 {
                came.place = Some(self.place());
            } else if tx.clock() > *came.until.get_or_insert(tx.clock() + DIALOG_WAIT) {
                return false;
            }
        } else if !dialog {
            let id = came.from.window;
            let stays = came.place != Some(self.place())
                || self.shows_signin()
                || !self.has_window(id)
                || !self.win_ui(id).native.is_open();
            if stays {
                return false;
            }
            self.win_ui_mut(id).frame.opener.back = Some(came.from);
            tx.focus_window(id.key());
            return true;
        }
        self.frame.opener.came = Some(came);
        false
    }

    /// True when another window has something to draw.
    pub(super) fn poll_dialog_focus(&mut self, tx: &mut Tx) -> bool {
        // These count as modals too, and each hands the focus back itself.
        let popover = self.menu.is_some()
            || self.picker.is_some()
            || self.title_menu_open()
            || self.day_calendar_open()
            || self.search.controls.is_open()
            || self.files_picker_open();
        let dialog = self.modal_open() && !popover;
        if let Some(back) = self.frame.opener.back.take() {
            let selected = self.view.selected.clone();
            match back.on {
                Some(on) => self.give_back(on, selected, tx),
                None => {
                    self.blur_boxes();
                    self.focus_composer(self.pane(back.slot));
                }
            }
            return false;
        }
        let sent = self.in_main() && !popover && self.poll_came(dialog, tx);
        // A large view that stepped goes to the picture it shows.
        if self.stepping() {
            self.frame.opener.at = None;
        }
        if dialog {
            if !std::mem::replace(&mut self.frame.opener.open, true) && !tx.focus_visible() {
                self.frame.opener.at = None;
            }
            return sent;
        }
        if popover {
            return sent;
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
            return sent;
        }
        // Not once the dialog took you to another conversation, or signed you out.
        let Some((at, selected)) = self.frame.opener.at.take() else {
            return sent;
        };
        if self.shows_signin() || selected != self.view.selected {
            return sent;
        }
        self.give_back(at, selected, tx);
        sent
    }

    fn give_back(&mut self, at: At, selected: Option<String>, tx: &mut Tx) {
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
