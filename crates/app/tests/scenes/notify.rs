//! The phase 8 T11a scenes: the bell menu, the Pause notifications menu and the paused rail.

use super::{sections_ready, wait};
use rune::Runtime;
use rusty_slack::ui::State;

fn open_random(rt: &mut Runtime<State>) {
    sections_ready(rt);
    rt.click("CDEMORND");
    wait(rt, "the bell", |s| {
        s.view_state().selected.as_deref() == Some("CDEMORND") && s.view_state().bell.is_some()
    });
}

fn frames(rt: &mut Runtime<State>) {
    for _ in 0..10 {
        rt.frame(0.05);
    }
}

/// The bell menu under the header's bell.
pub fn bell_menu(rt: &mut Runtime<State>) {
    open_random(rt);
    rt.click("header-bell");
    frames(rt);
}

/// The Pause notifications rows beside your avatar.
pub fn pause_menu(rt: &mut Runtime<State>) {
    open_random(rt);
    rt.click("rail-self");
    rt.click("profile-menu-pause");
    frames(rt);
}

/// Paused: the zzz badge on the avatar.
pub fn rail_paused(rt: &mut Runtime<State>) {
    pause_menu(rt);
    rt.click("pause-0");
    wait(rt, "the pause", |s| s.view_state().dnd_badge);
    frames(rt);
}

/// Preferences on Notifications, with the weekday schedule on.
pub fn prefs_notifications(rt: &mut Runtime<State>) {
    sections_ready(rt);
    rt.key(rune::KeyEvent {
        key: rune::Key::Command(','),
        mods: rune::Mods::CMD,
    });
    rt.click("prefs-nav-notifications");
    frames(rt);
    // Below the exceptions.
    rt.update(|_, tx| tx.scroll_into_view("notif-days"));
    frames(rt);
    rt.click("notif-days");
    rt.click("notif-days-weekdays");
    wait(rt, "the schedule", |s| {
        s.view_state().notify_pane.schedule.enabled
    });
    frames(rt);
}

/// Preferences on Notifications, scrolled to the exceptions.
pub fn prefs_notification_exceptions(rt: &mut Runtime<State>) {
    sections_ready(rt);
    rt.key(rune::KeyEvent {
        key: rune::Key::Command(','),
        mods: rune::Mods::CMD,
    });
    rt.click("prefs-nav-notifications");
    wait(rt, "the exceptions", |s| {
        s.view_state().notify_pane.exceptions.len() == 5
    });
    frames(rt);
    rt.update(|_, tx| tx.scroll_into_view("exc-reset-DDEMO2"));
    frames(rt);
}

/// The same pane scrolled to the bottom: Sounds.
pub fn prefs_notifications_sound(rt: &mut Runtime<State>) {
    prefs_notifications(rt);
    for _ in 0..5 {
        rt.wheel(700.0, 400.0, -300.0);
        rt.frame(1.0 / 60.0);
    }
    // In a small window the wheel may miss the pane.
    rt.update(|_, tx| tx.scroll_into_view("here-focused-sound"));
    frames(rt);
}

/// The menu of the default reminder time, under the sounds.
pub fn prefs_reminder_menu(rt: &mut Runtime<State>) {
    prefs_notifications_sound(rt);
    rt.click("here-remind");
    frames(rt);
}

/// A message with your keyword in it, highlighted.
pub fn keyword_highlight(rt: &mut Runtime<State>) {
    sections_ready(rt);
    wait(rt, "rows", |s| {
        s.view_state()
            .messages
            .iter()
            .any(|m| !m.keyword_hits.is_empty())
    });
    frames(rt);
}
