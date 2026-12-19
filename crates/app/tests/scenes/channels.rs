//! The channel browser, create channel and Add channels scenes (phase 5 T12a).

use super::{center, sections_ready, type_text, wait};
use rune::{Key, KeyEvent, Mods, Runtime};
use rusty_slack::ui::State;

fn open_browser(rt: &mut Runtime<State>) {
    sections_ready(rt);
    rt.key(KeyEvent {
        key: Key::Command('l'),
        mods: Mods {
            shift: true,
            ..Mods::CMD
        },
    });
    rt.frame(1.0 / 60.0);
    wait(rt, "the channels", |s| {
        s.view_state()
            .browser
            .as_ref()
            .is_some_and(|b| !b.loading && !b.rows.is_empty())
    });
}

/// Cmd+Shift+L: every public channel, joined ones marked, the first row selected.
pub fn browser(rt: &mut Runtime<State>) {
    open_browser(rt);
}

/// A query, and the pointer on the second row so its Join button shows.
pub fn browser_search(rt: &mut Runtime<State>) {
    open_browser(rt);
    type_text(rt, "e");
    wait(rt, "the filter", |s| {
        s.view_state()
            .browser
            .as_ref()
            .is_some_and(|b| b.query == "e" && b.rows.len() > 2)
    });
    let key = {
        let id = &rt.state.view_state().browser.as_ref().unwrap().rows[1].id;
        format!("browse-{id}")
    };
    let (x, y) = center(rt, &key);
    rt.pointer_move(x, y);
    rt.frame(1.0 / 60.0);
}

fn add_channels(rt: &mut Runtime<State>) {
    sections_ready(rt);
    rt.click("add-channels");
    rt.frame(1.0 / 60.0);
}

/// The Add channels menu.
pub fn add_channels_menu(rt: &mut Runtime<State>) {
    add_channels(rt);
}

/// Create a channel, a name typed with spaces and capitals.
pub fn create_channel(rt: &mut Runtime<State>) {
    add_channels(rt);
    rt.click("add-channels-create");
    rt.frame(1.0 / 60.0);
    type_text(rt, "Plan Budget");
}

/// A taken name, refused, with Make private on.
pub fn create_channel_error(rt: &mut Runtime<State>) {
    add_channels(rt);
    rt.click("add-channels-create");
    rt.frame(1.0 / 60.0);
    type_text(rt, "general");
    rt.click("form-toggle");
    rt.click("form-submit");
    wait(rt, "the refusal", |s| {
        s.view_state()
            .create_channel
            .as_ref()
            .is_some_and(|c| c.error.is_some())
    });
}
