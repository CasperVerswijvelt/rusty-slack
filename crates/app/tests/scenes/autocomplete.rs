//! The composer autocomplete scenes (phase 8 T5): each list open over the channel composer.

use rune::{Key, KeyEvent, Mods, Runtime};
use rusty_slack::ui::State;

fn type_text(rt: &mut Runtime<State>, s: &str) {
    rt.key(KeyEvent {
        key: Key::Text(s.into()),
        mods: Mods::NONE,
    });
    rt.frame(1.0 / 60.0);
}

/// `@`: people, groups and broadcasts.
pub fn people(rt: &mut Runtime<State>) {
    type_text(rt, "Thanks @");
}

/// `:sm`: emoji with their glyphs.
pub fn emoji(rt: &mut Runtime<State>) {
    type_text(rt, "Nice work :sm");
}

/// `#`: channels.
pub fn channels(rt: &mut Runtime<State>) {
    type_text(rt, "See #");
}

/// `/`: the commands.
pub fn commands(rt: &mut Runtime<State>) {
    type_text(rt, "/");
}
