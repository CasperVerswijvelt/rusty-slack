//! The profile and status scenes (phase 7 T8).

use super::{open_channel, wait};
use rune::{Key, KeyEvent, Mods, Runtime};
use rusty_slack::ui::{self, State};

const BARBARA: &str = "UDEMO6";

/// #announcements: Barbara's name carries her status emoji.
pub fn names(rt: &mut Runtime<State>) {
    open_channel(rt, "CDEMOANN");
}

/// Barbara's profile popover over #announcements.
pub fn profile(rt: &mut Runtime<State>) {
    names(rt);
    let ts = rt
        .state
        .view_state()
        .messages
        .iter()
        .filter(|m| m.show_header && m.author_id.as_deref() == Some(BARBARA))
        .map(|m| m.ts.clone())
        .find(|ts| {
            rt.elements()
                .iter()
                .any(|e| e.key.as_deref() == Some(&format!("author-{ts}")))
        })
        .expect("a drawn message of Barbara's");
    rt.click(&format!("author-{ts}"));
    wait(rt, "the profile", |s| s.view_state().profile.is_some());
    for _ in 0..4 {
        rt.frame(1.0 / 60.0);
    }
}

/// The set-status modal with its recents and presets.
pub fn status(rt: &mut Runtime<State>) {
    names(rt);
    open_status(rt);
}

/// The modal over whatever shows: a narrow window has no channel to open.
pub fn open_status(rt: &mut Runtime<State>) {
    rt.on_key = Some(ui::on_key);
    rt.key(KeyEvent {
        key: Key::Command('y'),
        mods: Mods {
            shift: true,
            ..Mods::CMD
        },
    });
    rt.frame(1.0 / 60.0);
}

fn click(rt: &mut Runtime<State>, key: &str) {
    rt.update(|_, tx| tx.scroll_into_view(key.to_string()));
    for _ in 0..20 {
        rt.frame(0.05);
    }
    rt.click(key);
    for _ in 0..20 {
        rt.frame(0.05);
    }
}

/// A typed status, a chosen date and time, and "Pause notifications" ticked.
pub fn status_custom(rt: &mut Runtime<State>) {
    status(rt);
    fill_custom(rt);
}

pub fn fill_custom(rt: &mut Runtime<State>) {
    rt.key(KeyEvent {
        key: Key::Text("Heads down on the quarterly planning document until the review".into()),
        mods: Mods::NONE,
    });
    rt.frame(1.0 / 60.0);
    click(rt, "status-clear-after");
    click(rt, "status-clear-menu-custom");
    click(rt, "status-pause");
}

pub fn status_low_custom(rt: &mut Runtime<State>) {
    open_status(rt);
    fill_custom(rt);
}

pub fn status_low_calendar(rt: &mut Runtime<State>) {
    status_low_custom(rt);
    click(rt, "status-date");
}

pub fn status_calendar(rt: &mut Runtime<State>) {
    status_custom(rt);
    click(rt, "status-date");
}

/// A chosen time that has passed, and no pause.
pub fn status_past(rt: &mut Runtime<State>) {
    status(rt);
    click(rt, "status-clear-after");
    click(rt, "status-clear-menu-custom");
    click(rt, "status-date");
    for key in [Key::Left, Key::Enter] {
        rt.key(KeyEvent {
            key,
            mods: Mods::NONE,
        });
        rt.frame(1.0 / 60.0);
    }
    click(rt, "status-time");
    click(rt, "status-time-menu-0");
}
