//! The confirm an app asks for before a use of its control, in the shared confirm dialog. Cancel
//! sends nothing.

use crate::ui::{
    Pane, State,
    attachments::spans,
    modal::{self, Kind},
    theme::*,
};
use rune::{El, TextStyle, Tx, col};
use slack_core::Command;
use slack_core::interact::Stamp;
use slack_core::interact::control::Confirm;

/// Key of the confirm button: focused on open, so Enter confirms.
const OK_KEY: &str = "app-use-confirm-ok";

/// A use of a control that waits for its confirm.
pub(crate) struct PendingUse {
    /// The message it is in: the confirm goes with it. `None` for a dialog's.
    pub owner: Option<(Pane, String)>,
    /// The key of the control's element and what it showed: the confirm goes when that changes.
    pub anchor: String,
    pub stamp: Option<Stamp>,
    pub confirm: Confirm,
    pub command: Command,
    /// What Cancel sends: a multi menu still open in core is closed without its picks.
    pub cancel: Option<Command>,
}

pub(crate) fn view(s: &State, t: &Theme) -> Option<El> {
    let c = &s.confirm_use.as_ref()?.confirm;
    let body = col()
        .w_full()
        .children(spans(s, &c.text, t).into_iter().map(|e| {
            e.font(TextStyle::new(MODAL_BODY_FONT, 400.0).lh(MODAL_BODY_LINE_H))
                .color(t.text_strong)
        }));
    let dialog = modal::dialog(
        modal::Dialog {
            prefix: "app-use",
            title: c.title.clone().unwrap_or_else(|| "Are you sure?".into()),
            body,
            ok_key: OK_KEY,
            ok_label: c.confirm.clone(),
            cancel_label: c.deny.clone(),
            ok_kind: if c.danger {
                Kind::Danger
            } else {
                Kind::Primary
            },
        },
        t,
        |s: &mut State| s.drop_app_confirm(),
        |s: &mut State| {
            if let Some(p) = s.confirm_use.take() {
                s.command(p.command);
            }
        },
    );
    Some(dialog.on_mount(|_: &mut State, tx: &mut Tx| tx.focus(OK_KEY, true)))
}
