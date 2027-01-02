//! The pins and bookmarks scenes (phase 7 T10): #general with its bookmarks bar, header pin count
//! and pinned messages, the pinned list popover, and the add-a-bookmark form.

use super::{hover_key, open_channel, right_click, wait};
use rune::{Key, KeyEvent, Mods, Runtime};
use rusty_slack::ui::State;
use slack_core::{Command, HeaderTab, TabChange};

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

fn click(rt: &mut Runtime<State>, key: &str) {
    rt.click(key);
    for _ in 0..10 {
        rt.frame(0.05);
    }
}

/// "Edit tabs" with Pins hidden in it.
pub fn edit_tabs(rt: &mut Runtime<State>) {
    channel(rt);
    // A narrow or low window has "Edit tabs" in the header menu.
    let more = !crate::support::has_key(rt, "header-tab-add");
    click(
        rt,
        if more {
            "header-kebab"
        } else {
            "header-tab-add"
        },
    );
    click(rt, "header-edit-tabs");
    click(rt, "tabs-eye-pins");
    wait(rt, "Pins hidden", |s| {
        let rows = s.view_state().tabs.rows();
        rows.iter().any(|r| !r.shown)
    });
    for _ in 0..10 {
        rt.frame(0.05);
    }
}

/// The header once Pins is hidden.
pub fn pins_hidden(rt: &mut Runtime<State>) {
    channel(rt);
    rt.state.send(Command::ChangeTabs {
        conversation: "CDEMOGEN".into(),
        change: TabChange::Show(HeaderTab::Pins, false),
    });
    wait(rt, "Pins hidden", |s| {
        s.view_state().tabs.rows().iter().any(|r| !r.shown)
    });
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
    // A narrow window folds the folder under More.
    let folded = !crate::support::has_key(rt, "bookmark-BkDemoDir")
        && crate::support::has_key(rt, "bookmark-more");
    if folded {
        click(rt, "bookmark-more");
        click(rt, "bookmark-more-BkDemoDir");
    } else if crate::support::has_key(rt, "bookmark-BkDemoDir") {
        click(rt, "bookmark-BkDemoDir");
    } else {
        // A low window has no bar: the header menu holds the bookmarks.
        click(rt, "header-kebab");
        hover_key(rt, "header-menu-bookmarks");
        click(rt, "header-bookmark-BkDemoDir");
    }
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
