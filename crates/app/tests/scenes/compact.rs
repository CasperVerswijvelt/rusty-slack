//! Scenes of the compact message layout.

use super::*;

/// Picks Compact in Preferences and closes them.
pub fn pick(rt: &mut Runtime<State>) {
    prefs_messages(rt);
    rt.click("prefs-layout-compact");
    close(rt);
}

pub fn thread(rt: &mut Runtime<State>) {
    pick(rt);
    thread_open(rt);
}

/// The smallest window.
pub fn narrow(rt: &mut Runtime<State>) {
    pick(rt);
    rt.set_viewport(slack_core::MIN_WINDOW, 1.0);
    rt.frame(1.0 / 60.0);
}

pub fn prefs(rt: &mut Runtime<State>) {
    pick(rt);
    prefs_messages(rt);
}

pub fn pictures(rt: &mut Runtime<State>) {
    pick(rt);
    design_images(rt);
}

pub fn file_card(rt: &mut Runtime<State>) {
    pick(rt);
    design_file_card(rt);
}

pub fn new_line(rt: &mut Runtime<State>) {
    pick(rt);
    new_divider(rt);
}

pub fn saved(rt: &mut Runtime<State>) {
    pick(rt);
    message_saved(rt);
}

pub fn toolbar(rt: &mut Runtime<State>) {
    pick(rt);
    hover_toolbar(rt);
}

/// The pointer on a message that follows another: its time and toolbar.
pub fn follow_up(rt: &mut Runtime<State>) {
    pick(rt);
    let ts = rt
        .state
        .view_state()
        .messages
        .iter()
        .rev()
        .find(|m| !m.show_header)
        .expect("a follow-up")
        .ts
        .clone();
    hover_row(rt, &ts);
}

/// The 12-hour clock in the narrow time column.
pub fn twelve(rt: &mut Runtime<State>) {
    pick(rt);
    twelve_hour_full_names(rt);
}

pub fn edit(rt: &mut Runtime<State>) {
    pick(rt);
    inline_edit(rt);
}

pub fn ephemeral(rt: &mut Runtime<State>) {
    pick(rt);
    slash::ephemeral(rt);
}

pub fn unreads(rt: &mut Runtime<State>) {
    pick(rt);
    view_unreads(rt);
}

pub fn threads(rt: &mut Runtime<State>) {
    pick(rt);
    view_threads(rt);
}

pub fn links(rt: &mut Runtime<State>) {
    pick(rt);
    open_channel(rt, "CDEMOLNK");
}

/// Scrolled up to where a day begins: its line and the chip.
pub fn day_line(rt: &mut Runtime<State>) {
    pick(rt);
    open_channel(rt, "CDEMOFIRE");
    for _ in 0..200 {
        let list = crate::support::info(rt, "message-list")
            .expect("the list")
            .rect;
        rt.wheel(list[0] + list[2] / 2.0, list[1] + list[3] / 2.0, 100.0);
        for _ in 0..4 {
            rt.frame(0.05);
        }
        let low = |e: &rune::ElementInfo| {
            e.key.as_deref() == Some("day-line") && e.rect[1] > list[1] + 100.0 && !e.exiting
        };
        if rt.elements().iter().any(low) {
            return;
        }
    }
    panic!("no day line");
}
