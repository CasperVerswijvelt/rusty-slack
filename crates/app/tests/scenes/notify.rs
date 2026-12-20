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

/// The Pause notifications rows beside the active workspace tile.
pub fn pause_menu(rt: &mut Runtime<State>) {
    open_random(rt);
    let tile = format!("workspace-tile-{}", rt.state.view_state().team_id);
    rt.click(&tile);
    rt.click("workspace-menu-pause");
    frames(rt);
}

/// Paused: the zzz badge on the avatar.
pub fn rail_paused(rt: &mut Runtime<State>) {
    pause_menu(rt);
    rt.click("pause-0");
    wait(rt, "the pause", |s| s.view_state().dnd_badge);
    frames(rt);
}
