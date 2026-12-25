//! Dragging workspace tiles in the rail and tab rows in Preferences > Navigation into another
//! order: what the drop does, what cancels it, and how the result moves.

use crate::support;
use rune::{Env, Key, Mods, Runtime};
use rusty_slack::ui::{self, State};
use slack_core::RailTab;
use std::sync::{PoisonError, RwLock};
use support::folds::{FRAME, rect};
use support::{demo_state, has_key, launch, press, settle, step, wait};

/// Reduce Motion is one global switch: the test that turns it on runs alone.
static MOTION: RwLock<()> = RwLock::new(());

const LINE: &str = "drop-line";
const FIRST: &str = "workspace-tile-TDEMO";
const SECOND: &str = "workspace-tile-TDEMO2";

fn two() -> Runtime<State> {
    let state = State::demo(None, false, chrono_tz::Tz::UTC, None);
    let mut rt = launch(state, true);
    wait(&mut rt, "both workspaces", |s| {
        s.workspace_teams().0.len() == 2
    });
    rt
}

fn teams(rt: &Runtime<State>) -> Vec<String> {
    rt.state.workspace_teams().0
}

fn point(rt: &Runtime<State>, key: &str, down: f32) -> (f32, f32) {
    let r = rect(rt, key);
    (r[0] + r[2].min(60.0) / 2.0, r[1] + r[3] * down)
}

/// Presses `key` and drags it to `to`, without letting go.
fn drag(rt: &mut Runtime<State>, key: &str, to: (f32, f32)) {
    let from = point(rt, key, 0.5);
    rt.pointer_move(from.0, from.1);
    rt.pointer_down(from.0, from.1);
    rt.pointer_move(from.0 + 6.0, from.1 + 6.0);
    rt.frame(FRAME);
    rt.pointer_move(to.0, to.1);
    rt.frame(FRAME);
}

fn drop_at(rt: &mut Runtime<State>, to: (f32, f32)) {
    rt.pointer_up(to.0, to.1);
    rt.frame(0.0);
}

fn navigation(rt: &mut Runtime<State>) {
    press(rt, Key::Command(','), Mods::CMD);
    rt.click("prefs-nav-navigation");
    settle(rt);
}

fn tabs(rt: &Runtime<State>) -> Vec<RailTab> {
    let mut rows: Vec<(f32, RailTab)> = [
        RailTab::Home,
        RailTab::Dms,
        RailTab::Activity,
        RailTab::Later,
        RailTab::Files,
    ]
    .into_iter()
    .map(|t| (rect(rt, &format!("nav-row-{}", t.id()))[1], t))
    .collect();
    rows.sort_by(|a, b| a.0.total_cmp(&b.0));
    rows.into_iter().map(|r| r.1).collect()
}

#[test]
fn a_dragged_workspace_takes_its_new_place_and_cmd_1_follows() {
    let _motion = MOTION.read().unwrap_or_else(PoisonError::into_inner);
    let mut rt = two();
    let was = rect(&rt, FIRST)[1];
    let to = point(&rt, SECOND, 0.8);
    drag(&mut rt, FIRST, to);
    assert!(rt.is_app_dragging());
    assert!(has_key(&rt, LINE));
    drop_at(&mut rt, to);
    assert_eq!(teams(&rt), ["TDEMO2", "TDEMO"]);
    assert_eq!(rt.state.view_state().team_id, "TDEMO", "still active");
    assert!(!has_key(&rt, LINE));
    settle(&mut rt);
    assert!((rect(&rt, SECOND)[1] - was).abs() < 0.5);
    assert!(!has_key(&rt, "workspace-menu-signout"), "no click");
    press(&mut rt, Key::Command('1'), Mods::CMD);
    assert_eq!(rt.state.view_state().team_id, "TDEMO2");
}

#[test]
fn a_dragged_tile_glides_and_lands_at_once_with_reduce_motion() {
    for reduced in [false, true] {
        let _motion = MOTION.write().unwrap_or_else(PoisonError::into_inner);
        let mut rt = two();
        rt.set_system_reduced_motion(reduced);
        rt.frame(FRAME);
        let (from, was) = (rect(&rt, SECOND)[1], rect(&rt, FIRST)[1]);
        let to = point(&rt, FIRST, 0.2);
        drag(&mut rt, SECOND, to);
        drop_at(&mut rt, to);
        for _ in 0..4 {
            step(&mut rt, FRAME);
        }
        let mid = rect(&rt, SECOND)[1];
        if reduced {
            assert!((mid - was).abs() < 0.5, "at once: {mid} {was}");
        } else {
            assert!(mid > was + 0.5 && mid < from - 0.5, "{was} {mid} {from}");
        }
        settle(&mut rt);
        assert!((rect(&rt, SECOND)[1] - was).abs() < 0.5);
        rt.set_system_reduced_motion(false);
    }
}

#[test]
fn escape_cancels_a_tile_drag_and_clicks_still_work() {
    let _motion = MOTION.read().unwrap_or_else(PoisonError::into_inner);
    let mut rt = two();
    let to = point(&rt, SECOND, 0.8);
    drag(&mut rt, FIRST, to);
    assert!(has_key(&rt, LINE));
    press(&mut rt, Key::Escape, Mods::NONE);
    assert!(!rt.is_app_dragging() && !has_key(&rt, LINE));
    drop_at(&mut rt, to);
    assert_eq!(teams(&rt), ["TDEMO", "TDEMO2"]);
    // A click on the other tile switches, one on the active tile opens its menu.
    rt.click(SECOND);
    settle(&mut rt);
    assert_eq!(rt.state.view_state().team_id, "TDEMO2");
    rt.click(SECOND);
    settle(&mut rt);
    assert!(has_key(&rt, "workspace-menu-signout"));
}

#[test]
fn one_workspace_the_add_tile_and_the_items_do_not_drag() {
    let _motion = MOTION.read().unwrap_or_else(PoisonError::into_inner);
    let mut rt = launch(demo_state(), true);
    wait(&mut rt, "the view", |s| s.view_state().sections_editable);
    for key in [FIRST, "rail-add", "rail-tile-DMs", "rail-tile-More"] {
        drag(&mut rt, key, (20.0, 500.0));
        assert!(!rt.is_app_dragging(), "{key}");
        rt.pointer_up(20.0, 500.0);
        settle(&mut rt);
    }
    let mut rt = two();
    for key in ["rail-add", "rail-tile-DMs", "rail-tile-More"] {
        drag(&mut rt, key, (20.0, 500.0));
        assert!(!rt.is_app_dragging(), "{key}");
        rt.pointer_up(20.0, 500.0);
        settle(&mut rt);
    }
}

#[test]
fn a_short_rail_scrolls_under_a_dragged_tile() {
    let _motion = MOTION.read().unwrap_or_else(PoisonError::into_inner);
    let state = State::demo(None, false, chrono_tz::Tz::UTC, None);
    let mut rt = Runtime::new(state, ui::view, (1200.0, 400.0), Env::new(true, 1.0));
    rt.frame(0.0);
    wait(&mut rt, "both workspaces", |s| {
        s.workspace_teams().0.len() == 2
    });
    let max = rt.scroll_max_f64("rail-scroll").unwrap().1 as f32;
    assert!(max > 20.0, "too short: {max}");
    let was = rect(&rt, SECOND)[1];
    let scroll = rect(&rt, "rail-scroll");
    let to = (scroll[0] + 20.0, scroll[1] + scroll[3] - 4.0);
    drag(&mut rt, FIRST, to);
    for _ in 0..120 {
        step(&mut rt, FRAME);
    }
    assert!(was - rect(&rt, SECOND)[1] > 20.0);
    drop_at(&mut rt, to);
}

#[test]
fn a_tab_row_drags_past_a_hidden_one() {
    let _motion = MOTION.read().unwrap_or_else(PoisonError::into_inner);
    let mut rt = two();
    navigation(&mut rt);
    rt.click("nav-tab-dms");
    settle(&mut rt);
    let to = point(&rt, "nav-row-activity", 0.8);
    drag(&mut rt, "nav-row-home", to);
    assert!(has_key(&rt, LINE));
    drop_at(&mut rt, to);
    settle(&mut rt);
    use RailTab::{Activity, Dms, Files, Home, Later};
    assert_eq!(tabs(&rt), [Dms, Activity, Home, Later, Files]);
    settle(&mut rt);
    assert!(rect(&rt, "rail-Activity")[1] < rect(&rt, "rail-Home")[1]);
    assert!(!has_key(&rt, "rail-DMs"), "still hidden");
    // The hidden one is dragged too, and the check box and arrows still work.
    let to = point(&rt, "nav-row-files", 0.8);
    drag(&mut rt, "nav-row-dms", to);
    drop_at(&mut rt, to);
    settle(&mut rt);
    assert_eq!(tabs(&rt), [Activity, Home, Later, Files, Dms]);
    rt.click("nav-up-dms");
    settle(&mut rt);
    assert_eq!(tabs(&rt), [Activity, Home, Later, Dms, Files]);
    rt.click("nav-tab-dms");
    settle(&mut rt);
    assert!(has_key(&rt, "rail-DMs"));
}

#[test]
fn escape_cancels_only_the_row_drag_and_preferences_stay_open() {
    let _motion = MOTION.read().unwrap_or_else(PoisonError::into_inner);
    let mut rt = two();
    navigation(&mut rt);
    let before = tabs(&rt);
    let to = point(&rt, "nav-row-later", 0.8);
    drag(&mut rt, "nav-row-dms", to);
    assert!(rt.is_app_dragging() && has_key(&rt, LINE));
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);
    assert!(!rt.is_app_dragging() && !has_key(&rt, LINE));
    assert!(has_key(&rt, "prefs"));
    drop_at(&mut rt, to);
    settle(&mut rt);
    assert!(has_key(&rt, "prefs"), "the release after it");
    assert_eq!(tabs(&rt), before);
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);
    assert!(!has_key(&rt, "prefs"));
}
