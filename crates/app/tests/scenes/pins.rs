//! The pins and bookmarks scenes (phase 7 T10): #general with its bookmarks bar, header pin count
//! and pinned messages, the pinned list popover, and the add-a-bookmark form.

use super::{open_channel, wait};
use rune::{Key, KeyEvent, Mods, Runtime};
use rusty_slack::ui::State;

/// #general: bookmarks bar, pin count in the header, pinned rows with their line and tint.
pub fn channel(rt: &mut Runtime<State>) {
    open_channel(rt, "CDEMOGEN");
    wait(rt, "pins and bookmarks", |s| {
        let v = s.view_state();
        !v.bookmarks.is_empty()
    });
    for _ in 0..20 {
        rt.frame(0.05);
    }
}

/// The pinned list popover open under the header's pin button.
pub fn list(rt: &mut Runtime<State>) {
    channel(rt);
    rt.click("header-pins");
    wait(rt, "the pinned list", |s| {
        s.view_state()
            .pins
            .as_ref()
            .is_some_and(|p| p.status == slack_core::PinsStatus::Ready)
    });
}

fn right_click(rt: &mut Runtime<State>, key: &str) {
    let r = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("{key} not shown"))
        .rect;
    let (x, y) = (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    rt.frame(1.0 / 60.0);
}

fn click(rt: &mut Runtime<State>, key: &str) {
    rt.click(key);
    for _ in 0..10 {
        rt.frame(0.05);
    }
}

/// A link chip's own menu.
pub fn chip_menu(rt: &mut Runtime<State>) {
    channel(rt);
    right_click(rt, "bookmark-BkDemo1");
}

/// The folder's links.
pub fn folder_menu(rt: &mut Runtime<State>) {
    channel(rt);
    click(rt, "bookmark-BkDemoDir");
}

/// A link's own menu, in place of the folder's.
pub fn folder_link_menu(rt: &mut Runtime<State>) {
    folder_menu(rt);
    right_click(rt, "bookmark-folder-BkDemoDir1");
}

/// The edit form of a link with an emoji.
pub fn edit(rt: &mut Runtime<State>) {
    chip_menu(rt);
    click(rt, "bookmark-edit");
}

/// The question before a folder is removed.
pub fn remove(rt: &mut Runtime<State>) {
    channel(rt);
    right_click(rt, "bookmark-BkDemoDir");
    click(rt, "bookmark-remove");
}

/// The add-a-bookmark form with a link typed.
pub fn add(rt: &mut Runtime<State>) {
    channel(rt);
    rt.click("bookmark-add");
    rt.frame(1.0 / 60.0);
    rt.click("header-add-bookmark");
    rt.frame(1.0 / 60.0);
    rt.key(KeyEvent {
        key: Key::Text("https://example.com/handbook".into()),
        mods: Mods::NONE,
    });
    rt.frame(1.0 / 60.0);
}
