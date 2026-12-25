//! What Return does in a message box (Preferences > Messages). Cmd+Return (Ctrl+Return off
//! macOS) sends in both modes, in lists, quotes and code too, and with suggestions open. Plain
//! Return on an open list accepts, which the box's own key handler does.

use super::{State, keys};
use rune::{El, KeyEvent, Tx};
use slack_core::EnterKey;
use slack_core::shortcuts::{self, BoxAction, Platform};

/// `field`, a message box, with Return as the setting says, sending by `send`. Call it last: an
/// `on_key_preview` set after it would replace the one added here.
pub(super) fn field(
    s: &State,
    field: El,
    send: impl Fn(&mut State, &mut Tx) + Clone + 'static,
) -> El {
    let chord = send.clone();
    field
        // Read each frame, so an open draft follows a change.
        .return_inserts_newline(s.settings.enter == EnterKey::NewLine)
        .chain_on_key_preview(move |s: &mut State, ev: &KeyEvent, tx: &mut Tx| {
            match keys::box_action(ev, tx.physical_key()) {
                Some(BoxAction::Send) => {
                    s.ac.clear();
                    chord(s, tx);
                    true
                }
                // Only a composer has a snippet dialog (`snippet_modal::shortcut`).
                Some(BoxAction::Snippet) => true,
                _ => false,
            }
        })
        .on_submit(send)
}

/// The shortcut of Send, for its tooltip.
pub(super) fn send_keys(s: &State) -> Vec<String> {
    shortcuts::send_keycaps(Platform::here(), s.settings.enter)
}
