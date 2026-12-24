//! Scenes of Preferences > Navigation and the rail with tabs hidden.

use super::settings::close;
use super::*;

fn frames(rt: &mut Runtime<State>) {
    for _ in 0..10 {
        rt.frame(0.05);
    }
}

/// The pane with DMs and Activity hidden.
pub fn pane(rt: &mut Runtime<State>) {
    cmd(rt, ',');
    for k in ["prefs-nav-navigation", "nav-tab-dms", "nav-tab-activity"] {
        rt.click(k);
        frames(rt);
    }
}

/// The rail without them: Activity's count shows on More.
pub fn rail(rt: &mut Runtime<State>) {
    pane(rt);
    close(rt);
    rt.state.edit_view(|v| v.activity_unread = 2);
    rt.invalidate();
    frames(rt);
}

pub fn more(rt: &mut Runtime<State>) {
    rail(rt);
    rt.click("rail-tile-More");
    frames(rt);
}
