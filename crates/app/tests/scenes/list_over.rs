//! The channel list over the messages, in a window with no room to dock it.

use super::shell_sidebar::{right_click, sections_ready};
use super::{snap, vip};
use crate::support;
use rune::Runtime;
use rusty_slack::ui::State;

fn frames(rt: &mut Runtime<State>) {
    for _ in 0..20 {
        rt.frame(0.05);
    }
}

pub fn list(rt: &mut Runtime<State>) {
    sections_ready(rt);
    // A window with no room beside 320 pt of messages. The zoom200 variant's already has none.
    if !support::has_key(rt, "list-show") {
        rt.set_viewport((640.0, 480.0), 1.0);
        frames(rt);
    }
    rt.click("list-show");
    frames(rt);
}

pub fn row_menu(rt: &mut Runtime<State>) {
    list(rt);
    snap::reveal(rt, "CDEMOANN");
    right_click(rt, "CDEMOANN");
    frames(rt);
}

pub fn add_channels(rt: &mut Runtime<State>) {
    list(rt);
    snap::reveal(rt, "add-channels");
    rt.click("add-channels");
    frames(rt);
}

/// "VIP unreads" at the top of the list, with a row's menu.
pub fn vip_rows(rt: &mut Runtime<State>) {
    vip::sidebar(rt);
    list(rt);
}
