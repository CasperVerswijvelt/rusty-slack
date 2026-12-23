//! The New message scenes (phase 5 T12b).

use super::{cmd, type_text, wait};
use rune::{Key, KeyEvent, Mods, Runtime};
use rusty_slack::ui::State;
use slack_core::NEW_MESSAGE_KEY;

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

/// A person chipped, a message typed and two files waiting.
pub fn new_message_files(rt: &mut Runtime<State>) {
    new_message_chips(rt);
    // Empties the query, so the dropdown goes.
    rt.key(KeyEvent {
        key: Key::Backspace,
        mods: Mods::NONE,
    });
    let dir = std::env::temp_dir().join(format!("new-message-scene-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let paths = ["Quarterly plan.pdf", "budget.xlsx"].map(|name| {
        let p = dir.join(name);
        std::fs::write(&p, vec![b'a'; 48_000]).unwrap();
        p
    });
    rt.click("composer-input");
    cmd(rt, 'o');
    rt.resolve_file_dialog_files(Some(paths.to_vec())).unwrap();
    rt.frame(1.0 / 60.0);
    wait(rt, "the uploads", |s| {
        let strip = s.view_state().pending_files.get(NEW_MESSAGE_KEY);
        strip.is_some_and(|p| p.files.len() == 2 && p.files.iter().all(|f| f.progress.is_none()))
    });
}
