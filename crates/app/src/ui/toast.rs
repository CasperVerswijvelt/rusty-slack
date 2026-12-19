//! The toast: core's one-line notice (`ViewState.toast`) as a dark pill at the bottom centre of
//! the message pane, with an Undo button when core offers one. Core clears it on a timer; the
//! pill is keyed by `seq`, so a new toast fades in as the old one fades out (over `Motion::SHORT`).

use super::{State, clickable::clickable, switcher::fade_in_out, theme::*};
use rune::{El, TextStyle, Tx, row, text};

/// Key of the Undo button.
pub(super) const UNDO_KEY: &str = "toast-undo";

/// The strip the pill sits in: always there, empty while there is no toast, so the pill can
/// fade out inside it. Pinned to the pane's bottom edge.
pub(super) fn slot(s: &State, t: &Theme) -> El {
    let pill = s.view_state().toast.as_ref().map(|toast| {
        let mut pill = row()
            .key(format!("toast-{}", toast.seq))
            .role("status")
            .label(toast.text.clone())
            .h(TOAST_H)
            .px(TOAST_PAD_X)
            .gap(TOAST_GAP)
            .radius(TOAST_H / 2.0)
            .fill(t.toast_bg)
            .center_y()
            .child(
                text(toast.text.clone())
                    .font(TextStyle::new(TOAST_FONT, 400.0))
                    .color(t.toast_text),
            );
        if let Some(undo) = toast.undo.clone() {
            pill = pill.child(clickable(
                row().key(UNDO_KEY).role("button").label("Undo").child(
                    text("Undo")
                        .font(TextStyle::new(TOAST_FONT, 700.0))
                        .color(t.toast_action),
                ),
                t.hover_pane,
                Some(move |s: &mut State, _: &mut Tx| s.command(undo.clone())),
            ));
        }
        fade_in_out(pill)
    });
    row()
        .key("toast")
        .pin(Some(0.0), None, Some(0.0), Some(TOAST_BOTTOM))
        .center()
        .children(pill)
}
