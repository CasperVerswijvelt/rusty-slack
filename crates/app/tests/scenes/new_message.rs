//! The New message scenes (phase 5 T12b).

use super::{cmd, type_text, wait};
use rune::{Key, KeyEvent, Mods, Runtime};
use rusty_slack::ui::State;

/// Cmd+N: the empty To field and the hint.
pub fn new_message(rt: &mut Runtime<State>) {
    wait(rt, "the sections", |s| s.view_state().sections_editable);
    cmd(rt, 'n');
}

/// Two people chipped, a third being searched (the dropdown open), a message typed below.
pub fn new_message_chips(rt: &mut Runtime<State>) {
    new_message(rt);
    for query in ["gr", "ad"] {
        type_text(rt, query);
        wait(rt, "the people", |s| {
            let chips = s.new_message_people().unwrap_or_default();
            s.view_state().people.iter().any(|p| !chips.contains(&p.id))
        });
        rt.key(KeyEvent {
            key: Key::Enter,
            mods: Mods::NONE,
        });
        rt.frame(1.0 / 60.0);
    }
    rt.click("composer-input");
    type_text(rt, "Hi both, are you free for a quick sync?");
    rt.click("new-message-to");
    type_text(rt, "e");
    wait(rt, "the people", |s| !s.view_state().people.is_empty());
}
