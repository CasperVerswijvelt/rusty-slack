//! The toast: core's one-line notice (`ViewState.toast`) as a dark pill at the bottom centre of
//! the message pane, with an action button (core's `label`: Undo, View) when core offers one.
//! Core clears it on a timer, which waits while the pointer or the focus is on the pill. With an
//! accessibility client on, a toast with an action stays 60 s. The pill is keyed by `seq`, so a
//! new toast fades in as the old one fades out (over `Motion::SHORT`).
//! While a dialog is open its scrim covers the pane, so the window draws the pill over it instead,
//! without the action: the dialog takes every press.

use super::{
    State,
    clickable::clickable,
    switcher::{fade_in_out, instant},
    theme::*,
};
use rune::{El, TextStyle, Tx, el, row, text};
use rune_kit::{FloatingPlacement, Placement};
use slack_core::{Command, ViewState};
use std::hash::{DefaultHasher, Hash, Hasher};

/// The action button's least width and its height: 24 pt.
const TOAST_ACTION_MIN: f32 = 24.0;
/// Key of the action button.
pub(super) const UNDO_KEY: &str = "toast-undo";

/// What is on the pill of toast `seq`.
#[derive(Default)]
pub(super) struct Hold {
    seq: u64,
    hover: bool,
    focus: bool,
}

/// Where the pill of toast `seq` was first placed ([`State::toast_place`]), and whether it has
/// moved from there.
#[derive(Default, Clone, Copy)]
pub(super) struct Said {
    seq: u64,
    place: u64,
    moved: bool,
}

impl Said {
    /// Whether the pill of toast `seq`, built at `place`, is still to be said: not once it was
    /// built elsewhere, which a screen reader would take for news.
    fn live(&mut self, seq: u64, place: u64) -> bool {
        if self.seq != seq {
            *self = Said {
                seq,
                place,
                moved: false,
            };
        }
        self.moved |= self.place != place;
        !self.moved
    }
}

#[derive(Clone, Copy)]
enum On {
    Pointer,
    Focus,
}

impl Hold {
    /// The pointer or the focus came onto the pill of toast `seq` or left it: whether it is
    /// held now. None for a late leave of an old pill, which changes nothing.
    fn set(&mut self, seq: u64, what: On, on: bool) -> Option<bool> {
        if self.seq != seq {
            if !on {
                return None;
            }
            *self = Hold {
                seq,
                ..Hold::default()
            };
        }
        match what {
            On::Pointer => self.hover = on,
            On::Focus => self.focus = on,
        }
        Some(self.hover || self.focus)
    }

    /// Lets go: the seq of the toast that was held, if one was.
    pub(super) fn release(&mut self) -> Option<u64> {
        let held = std::mem::take(self);
        (held.hover || held.focus).then_some(held.seq)
    }
}

impl State {
    /// What decides which slot holds the pill, and whether that slot is built anew: over a
    /// dialog, the conversation, a view, the search results or New message.
    fn toast_place(&self, over: bool) -> u64 {
        let v = &self.view;
        let view = v.view.as_ref().map(|d| std::mem::discriminant(&d.kind));
        let mut hash = DefaultHasher::new();
        (over, &v.team_id, &v.selected, view).hash(&mut hash);
        (v.search.is_some(), self.new_msg.is_some()).hash(&mut hash);
        hash.finish()
    }

    /// The toast, in the one window that shows it.
    pub(super) fn toast(&self) -> Option<&slack_core::Toast> {
        (self.view.toast.as_ref()).filter(|_| self.toast_in == self.win.id)
    }

    /// The main window took a view after `before`: a new toast goes to one window and stays.
    pub(super) fn place_toast(&mut self, before: &ViewState) {
        let seq = |v: &ViewState| v.toast.as_ref().map(|t| t.seq);
        if seq(&self.view) != seq(before) {
            self.toast_in = self.news_window(!self.taking_hidden);
        }
    }

    fn hold_toast(&mut self, seq: u64, what: On, on: bool) {
        if let Some(over) = self.frame.toast_hold.set(seq, what, on) {
            self.command(Command::ToastOver { seq, over });
        }
    }

    /// Before another workspace becomes active: a later leave would be told to that one.
    pub(super) fn release_toast(&mut self) {
        if let Some(seq) = self.frame.toast_hold.release() {
            self.command(Command::ToastOver { seq, over: false });
        }
    }

    /// The button of toast `seq`: its action, and the toast goes.
    fn use_toast(&mut self, seq: u64, action: &Command) {
        let used = Command::ToastUsed { seq };
        match action {
            // It may open in another workspace.
            Command::OpenComposer(target) => {
                self.command(used);
                self.open_recording(target);
            }
            // The action first: core takes an undo only while its toast is shown.
            action => {
                self.command(action.clone());
                self.command(used);
            }
        }
    }

    /// The undo key: what the shown toast's Undo button does. False without one.
    pub(super) fn undo_toast(&mut self) -> bool {
        let Some((seq, undo)) = self
            .toast()
            .and_then(|t| Some((t.seq, t.key_undo()?.clone())))
        else {
            return false;
        };
        self.use_toast(seq, &undo);
        true
    }
}

/// The strip the pill sits in: always there, empty while there is no toast, so the pill can
/// fade out inside it. With a composer (`composer` is its key) the pill's bottom is `TOAST_GAP_ABOVE`
/// above the composer's top, centred on it (so on the pane); without one it sits at the pane's
/// bottom edge.
pub(super) fn slot(s: &State, t: &Theme, composer: Option<&str>) -> El {
    let slot = swapped(s, !s.dialog_open(), true, t);
    match composer {
        // As wide as its pill, centred on the composer; the pill may take most of the pane, so a
        // margin stays on each side and the placement's window clamp never shifts it.
        Some(key) => FloatingPlacement::new(Placement::Top)
            .gap(TOAST_GAP_ABOVE)
            .apply(slot.max_w_frac(TOAST_MAX_FRAC), key),
        // Lower in a low window, clear of the empty view's button.
        None => slot.w_full().pin(
            Some(0.0),
            None,
            Some(0.0),
            Some((s.card_bottom() - TOAST_LOW_H).clamp(TOAST_LOW_BOTTOM, TOAST_BOTTOM)),
        ),
    }
}

/// The toast while a dialog is open: at the bottom of the window, over the dialog. Add it to the
/// window after every dialog.
pub(super) fn over_dialog(s: &State, t: &Theme) -> El {
    swapped(s, s.dialog_open(), false, t)
        .key("toast-over-dialog")
        .w_full()
        .px(TOAST_PAD_X)
        .pin(
            Some(0.0),
            None,
            Some(0.0),
            Some(TOAST_OVER_DIALOG_BOTTOM + s.bar_room()),
        )
}

/// A slot that holds the pill only `here`. The pill moves between the pane and the window with no
/// fade, so it is never drawn twice.
fn swapped(s: &State, here: bool, action: bool, t: &Theme) -> El {
    if here {
        instant("toast", strip(s, action, t))
    } else {
        instant("toast-away", row())
    }
}

/// The row holding the pill, if there is a toast.
fn strip(s: &State, action: bool, t: &Theme) -> El {
    // Told to core with each toast and each change.
    let reader = s.reader_on.get();
    let told = s.toast().map(|toast| {
        el().key(format!("toast-reader-{}-{reader}", toast.seq))
            .on_mount(move |s: &mut State, _: &mut Tx| s.command(Command::ReaderActive(reader)))
    });
    let pill = s.toast().map(|toast| {
        let seq = toast.seq;
        let mut said = s.frame.toast_said.get();
        let live = said.live(seq, s.toast_place(!action));
        s.frame.toast_said.set(said);
        let mut pill = row()
            .key(format!("toast-{}", toast.seq))
            .role(if live { "status" } else { "group" })
            .label(toast.text.clone())
            .h(TOAST_H)
            .max_w_full()
            .px(TOAST_PAD_X)
            .gap(TOAST_GAP)
            .radius(TOAST_H / 2.0)
            .fill(t.toast_bg)
            .border(1.0, t.divider)
            .shadow(6.0, 18.0, t.modal_shadow)
            .center_y()
            .on_hover_change(move |s: &mut State, inside: bool, _: &mut Tx| {
                s.hold_toast(seq, On::Pointer, inside)
            })
            .on_focus_within_change(move |s: &mut State, within, _: &mut Tx| {
                s.hold_toast(seq, On::Focus, within)
            })
            .child(
                text(toast.text.clone())
                    .font(TextStyle::new(TOAST_FONT, 400.0))
                    .color(t.toast_text)
                    // The words give way, the action stays.
                    .truncate(),
            );
        if let Some(undo) = toast.undo.clone().filter(|_| action) {
            pill = pill.child(clickable(
                row()
                    .key(UNDO_KEY)
                    .role("button")
                    .label(toast.label.clone())
                    .min_w(TOAST_ACTION_MIN)
                    .h(TOAST_ACTION_MIN)
                    .center()
                    // The pill is dark in both modes.
                    .focus_ring(RING_W, t.ring_offset, t.toast_text)
                    .child(
                        text(toast.label.clone())
                            .font(TextStyle::new(TOAST_FONT, 700.0))
                            .color(t.toast_action),
                    ),
                t.hover_pane,
                Some(move |s: &mut State, _: &mut Tx| s.use_toast(seq, &undo)),
            ));
        }
        fade_in_out(pill)
    });
    row().center().children(pill).children(told)
}

#[cfg(test)]
mod tests {
    use super::{Hold, On};

    #[test]
    fn a_late_leave_of_an_old_pill_keeps_the_new_ones_hold() {
        let mut hold = Hold::default();
        assert_eq!(hold.set(1, On::Pointer, true), Some(true));
        assert_eq!(hold.set(2, On::Focus, true), Some(true));
        assert_eq!(hold.set(1, On::Pointer, false), None);
        assert_eq!(hold.set(2, On::Pointer, false), Some(true));
        assert_eq!(hold.release(), Some(2));
        // Nothing held: a leave after that says nothing.
        assert_eq!(hold.release(), None);
        assert_eq!(hold.set(2, On::Focus, false), None);
    }
}
