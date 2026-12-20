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

/// The set-status modal with its presets.
pub fn status(rt: &mut Runtime<State>) {
    names(rt);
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
