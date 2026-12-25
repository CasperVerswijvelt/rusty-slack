//! A popover never runs past the window: the Recent list, opened over a long history in a short
//! window, ends inside it (its own list scrolls). Headless, on demo data.

use crate::support;
use rune::{Env, Runtime};
use rusty_slack::ui::{self, State};
use support::{demo_state, has_key, info, settle, wait};

const HEIGHT: f32 = 600.0;
/// The gap every popover keeps to the window edge.
const EDGE: f32 = 8.0;

#[test]
fn the_recent_popover_ends_inside_a_short_window() {
    // The history is built in a tall window, where the whole sidebar is clickable.
    let mut rt: Runtime<State> = Runtime::new(
        demo_state(),
        ui::view,
        (1200.0, 1600.0),
        Env::new(true, 1.0),
    );
    rt.frame(0.0);
    rt.frame(1.0 / 60.0);
    let ids: Vec<String> = rt
        .state
        .view_state()
        .sections
        .iter()
        .flat_map(|s| s.rows.iter().map(|r| r.id.clone()))
        .collect();
    let mut visited = 0;
    for id in ids {
        if !has_key(&rt, &id) {
            continue;
        }
        rt.click(&id);
        wait(&mut rt, "the channel", |s| {
            s.view_state().selected.as_deref() == Some(id.as_str())
        });
        visited += 1;
    }
    assert!(visited >= 14, "the demo has too few channels: {visited}");
    let mut rt = Runtime::new(rt.state, ui::view, (1200.0, HEIGHT), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(1.0 / 60.0);
    rt.click("nav-recent");
    settle(&mut rt);
    let menu = info(&rt, "nav-recent-menu")
        .expect("the Recent popover is open")
        .rect;
    let list = info(&rt, "nav-recent-list").expect("the list").rect;
    assert!(
        list[3] < visited as f32 * 40.0,
        "the history does not overflow: list {list:?}"
    );
    for (what, r) in [("popover", menu), ("its list", list)] {
        let bottom = r[1] + r[3];
        assert!(
            bottom <= HEIGHT - EDGE + 0.5,
            "the {what} ends at {bottom}, past the window ({HEIGHT}) less its edge gap: {r:?}"
        );
    }
}

/// The emoji picker has a fixed height: in a window shorter than it, it shrinks and stays whole
/// inside the window.
#[test]
fn the_emoji_picker_shrinks_in_a_short_window() {
    const SHORT: f32 = 360.0;
    let mut rt: Runtime<State> =
        Runtime::new(demo_state(), ui::view, (1200.0, SHORT), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(1.0 / 60.0);
    rt.click("composer-emoji");
    settle(&mut rt);
    let r = info(&rt, "emoji-picker").expect("the picker is open").rect;
    assert!(
        r[3] < ui::theme::PICKER_H,
        "the picker did not shrink: {r:?}"
    );
    assert!(
        r[1] >= EDGE - 0.5 && r[1] + r[3] <= SHORT - EDGE + 0.5,
        "the picker {r:?} is not inside the {SHORT} px window less its edge gap"
    );
    let grid = info(&rt, "emoji-grid").expect("the grid").rect;
    assert!(grid[1] + grid[3] <= SHORT - EDGE + 0.5, "grid {grid:?}");
}
