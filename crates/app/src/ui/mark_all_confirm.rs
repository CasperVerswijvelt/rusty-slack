//! "Mark everything as read?" before Shift+Esc and the Unreads view's button, when Preferences
//! ask for it. What is marked is decided when the user confirms, not when the dialog opens.

use super::{
    State,
    modal::{self, Kind, body_text},
    theme::*,
    views,
};
use rune::{El, Tx};
use slack_core::{Command, UnreadFilter, UnreadScope};

/// Key of the confirm button: focused on open, so Enter confirms.
const OK_KEY: &str = "mark-all-confirm-ok";

impl State {
    /// Marks every conversation read, after the confirm when that is on. Nothing unread: there
    /// is nothing to ask about.
    pub(super) fn ask_mark_all(&mut self) {
        self.ask_mark(UnreadFilter::All.into());
    }

    /// [`State::ask_mark_all`] for what the Unreads view shows under `scope`.
    pub(super) fn ask_mark(&mut self, scope: UnreadScope) {
        if !(self.settings.confirm_mark_all && self.view.any_unread) {
            self.mark_read_under(scope);
            return;
        }
        if let Some(back) = self.begin_modal() {
            self.confirm_mark_all = Some((back, scope));
        }
    }

    fn mark_read_under(&mut self, scope: UnreadScope) {
        self.command(match scope.is_everything() {
            true => Command::MarkAllRead,
            false => Command::MarkShownRead(scope),
        });
    }

    /// Once: a second press finds nothing.
    fn mark_all_confirmed(&mut self, _: &mut Tx) {
        if let Some((back, scope)) = self.confirm_mark_all.take() {
            self.mark_read_under(scope);
            self.restore_focus(back);
            self.dialog_takes(views::MARK_ALL_KEY, views::FILTER_KEY);
        }
    }

    fn mark_all_cancelled(&mut self) {
        if let Some((back, _)) = self.confirm_mark_all.take() {
            self.restore_focus(back);
        }
    }
}

pub(super) fn view(s: &State, t: &Theme) -> Option<El> {
    let (_, scope) = s.confirm_mark_all.as_ref()?;
    let (title, body) = scope.mark_question();
    let dialog = modal::dialog_with(
        modal::Dialog {
            prefix: "mark-all",
            title: title.into(),
            body: body_text(body, t),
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
