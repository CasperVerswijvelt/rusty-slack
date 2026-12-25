//! The toast: core's one-line notice (`ViewState.toast`) as a dark pill at the bottom centre of
//! the message pane, with an action button (core's `label`: Undo, View) when core offers one. Core clears it on a timer; the
//! pill is keyed by `seq`, so a new toast fades in as the old one fades out (over `Motion::SHORT`).
//! While a dialog is open its scrim covers the pane, so the window draws the pill over it instead,
//! without the action: the dialog takes every press.

use super::{
    State,
    clickable::clickable,
    switcher::{fade_in_out, instant},
    theme::*,
};
use rune::{El, TextStyle, Tx, row, text};
use rune_kit::{FloatingPlacement, Placement};
use slack_core::Command;

/// Key of the action button.
pub(super) const UNDO_KEY: &str = "toast-undo";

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
        None => slot
            .w_full()
            .pin(Some(0.0), None, Some(0.0), Some(TOAST_BOTTOM)),
    }
}

/// The toast while a dialog is open: at the bottom of the window, over the dialog. Add it to the
/// window after every dialog.
pub(super) fn over_dialog(s: &State, t: &Theme) -> El {
    swapped(s, s.dialog_open(), false, t)
        .key("toast-over-dialog")
        .w_full()
        .px(TOAST_PAD_X)
        .pin(Some(0.0), None, Some(0.0), Some(TOAST_OVER_DIALOG_BOTTOM))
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
    let pill = s.view_state().toast.as_ref().map(|toast| {
        let mut pill = row()
            .key(format!("toast-{}", toast.seq))
            .role("status")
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
                    // The pill is dark in both modes.
                    .focus_ring(RING_W, t.ring_offset, t.toast_text)
                    .child(
                        text(toast.label.clone())
                            .font(TextStyle::new(TOAST_FONT, 700.0))
                            .color(t.toast_action),
                    ),
                t.hover_pane,
                Some(move |s: &mut State, _: &mut Tx| match &undo {
                    Command::OpenComposer(target) => s.open_recording(target),
                    undo => s.command(undo.clone()),
                }),
            ));
        }
        fade_in_out(pill)
    });
    row().center().children(pill)
}
