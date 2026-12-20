//! The ephemeral reply scene (phase 8 T7): a command's answer under the last message.

use rune::{Key, KeyEvent, Mods, Runtime};
use rusty_slack::ui::State;

/// `/poll "q"` sent: the reply row with its label and Dismiss link.
pub fn ephemeral(rt: &mut Runtime<State>) {
    rt.key(KeyEvent {
        key: Key::Text("/poll \"q\"".into()),
        mods: Mods::NONE,
    });
    rt.frame(1.0 / 60.0);
    rt.key(KeyEvent {
        key: Key::Enter,
        mods: Mods::NONE,
    });
    rt.frame(1.0 / 60.0);
    super::wait(rt, "the reply", |s| !s.view_state().ephemerals.is_empty());
}
