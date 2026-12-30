//! Find in section, the alt text question, recently viewed files and the unread sections.

use super::pending_files;
use super::shell::sections_ready;
use super::support::{press, settle};
use rune::{Key, Mods, Runtime};
use rusty_slack::ui::State;

fn click(rt: &mut Runtime<State>, key: &str) {
    rt.click(key);
    rt.frame(1.0 / 60.0);
}

pub fn section_find(rt: &mut Runtime<State>) {
    sections_ready(rt);
    click(rt, "section-find-LDEMOCHAN");
}

/// Pictures, one without a description, sent with the reminder on.
pub fn alt_reminder(rt: &mut Runtime<State>) {
    press(rt, Key::Command(','), Mods::CMD);
    settle(rt);
    click(rt, "prefs-nav-messages");
    settle(rt);
    rt.update(|_, tx| tx.scroll_into_view("prefs-alt-reminder"));
    settle(rt);
    click(rt, "prefs-alt-reminder");
    press(rt, Key::Escape, Mods::NONE);
    settle(rt);
    pending_files::tiles(rt);
    click(rt, "composer-input");
    press(rt, Key::Enter, Mods::NONE);
    settle(rt);
}
