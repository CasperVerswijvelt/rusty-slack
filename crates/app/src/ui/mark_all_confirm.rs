//! "Mark everything as read?" before Shift+Esc and the Unreads view's button, when Preferences
//! ask for it. What is marked is decided when the user confirms, not when the dialog opens.

use super::{
    State,
    modal::{self, Kind, body_text},
    theme::*,
};
use rune::{El, Tx};
use slack_core::Command;

/// Key of the confirm button: focused on open, so Enter confirms.
const OK_KEY: &str = "mark-all-confirm-ok";

impl State {
    /// Marks every conversation read, after the confirm when that is on. Nothing unread: there
    /// is nothing to ask about.
    pub(super) fn ask_mark_all(&mut self) {
        if !(self.settings.confirm_mark_all && self.view.any_unread) {
            self.command(Command::MarkAllRead);
            return;
        }
        if let Some(back) = self.begin_modal() {
            self.confirm_mark_all = Some(back);
        }
    }

    /// Once: a second press finds nothing.
    fn mark_all_confirmed(&mut self, _: &mut Tx) {
        if let Some(back) = self.confirm_mark_all.take() {
            self.command(Command::MarkAllRead);
            self.restore_focus(back);
        }
    }

    fn mark_all_cancelled(&mut self) {
        if let Some(back) = self.confirm_mark_all.take() {
            self.restore_focus(back);
        }
    }
}

pub(super) fn view(s: &State, t: &Theme) -> Option<El> {
    s.confirm_mark_all.as_ref()?;
    let dialog = modal::dialog_with(
        modal::Dialog {
            prefix: "mark-all",
            title: "Mark everything as read?".into(),
            body: body_text(
                "This marks all your unread channels and direct messages as read.",
                t,
            ),
            ok_key: OK_KEY,
            ok_label: "Mark as read".into(),
            cancel_label: "Cancel".into(),
            ok_kind: Kind::Primary,
        },
        t,
        State::mark_all_cancelled,
        State::mark_all_confirmed,
    );
    Some(dialog.on_mount(|_: &mut State, tx: &mut Tx| tx.focus(OK_KEY, true)))
}
