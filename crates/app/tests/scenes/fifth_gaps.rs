//! Find in section, the alt text question, recently viewed files and the unread sections.

use super::pending_files;
use super::shell::sections_ready;
use super::support::{open_tab, press, settle, wait};
use super::unreads::view_unreads;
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

/// Unreads limited to one sidebar section, with the menu open over it.
pub fn unread_sections(rt: &mut Runtime<State>) {
    view_unreads(rt);
    click(rt, "unreads-sections");
    click(rt, "unreads-sections-1");
    wait(rt, "one section", unreads_ready_some);
    click(rt, "unreads-sections");
}

fn unreads_ready_some(s: &State) -> bool {
    let d = s.view_state().view.as_ref();
    let list = d.and_then(|d| d.unread_list());
    list.is_some_and(|l| l.sections.iter().any(|c| c.on))
        && d.is_some_and(|d| (d.unreads().iter()).all(|g| g.state == slack_core::ViewStatus::Ready))
}

/// The Files view with files looked at before.
pub fn files_recent(rt: &mut Runtime<State>) {
    rt.state.demo_looked_files();
    open_tab(rt, "Files");
    wait(rt, "recently viewed", |s| {
        let v = s.view_state();
        !v.files_bar.loading
            && !v.files_bar.loading_more
            && (v.view.as_ref()).is_some_and(|d| d.files().is_some_and(|f| !f.is_empty()))
    });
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
