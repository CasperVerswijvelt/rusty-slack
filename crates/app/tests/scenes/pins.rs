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
        v.pin_count.is_some() && !v.bookmarks.is_empty()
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

/// The add-a-bookmark form with a link typed.
pub fn add(rt: &mut Runtime<State>) {
    channel(rt);
    rt.click("bookmark-add");
    rt.frame(1.0 / 60.0);
    rt.key(KeyEvent {
        key: Key::Text("https://example.com/handbook".into()),
        mods: Mods::NONE,
    });
    rt.frame(1.0 / 60.0);
}
