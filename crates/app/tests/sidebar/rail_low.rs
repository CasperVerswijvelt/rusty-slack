//! The rail in a low window: whole tabs fold under More. Headless, on the demo.

use crate::rail::{find, frames, runtime};
use crate::support;
use rune::Runtime;
use rusty_slack::ui::State;
use slack_core::ViewKind;
use support::wait;

/// The tabs on the rail, top down.
fn rail_tabs(rt: &Runtime<State>) -> Vec<&'static str> {
    let names = ["Home", "DMs", "Activity", "Later", "Files", "More"];
    let drawn = |n: &&str| find(rt, &format!("rail-{n}")).is_some();
    names.into_iter().filter(drawn).collect()
}

/// No workspace tile, the add tile among them, is half drawn.
fn assert_whole_tiles(rt: &Runtime<State>, at: &str) {
    for key in ["workspace-tile-TDEMO", "workspace-tile-TDEMO2", "rail-add"] {
        let e = find(rt, key).expect("a tile");
        let seen = e.visible[3];
        assert!(seen < 0.5 || seen > e.rect[3] - 0.5, "{at}: {key} {seen}");
    }
}

/// Every tab on the rail is drawn whole: its tile and its name end above the + button.
fn assert_whole(rt: &Runtime<State>, at: &str) {
    let scroll = find(rt, "rail-scroll").expect("the rail").rect;
    let create = find(rt, "rail-create").expect("create").rect;
    assert!(scroll[1] + scroll[3] <= create[1] + 0.5, "{at}");
    for name in rail_tabs(rt) {
        let item = find(rt, &format!("rail-{name}")).expect("drawn").rect;
        let tile = find(rt, &format!("rail-tile-{name}")).expect("tile").rect;
        // The item ends in empty padding; the tile and the name under it are above that.
        let drawn = item[1] + item[3] - 14.0;
        assert!(
            drawn >= tile[1] + tile[3] && drawn <= scroll[1] + scroll[3] + 0.5,
            "{at}: {name}"
        );
    }
}

fn sized(w: f32, h: f32) -> Runtime<State> {
    let mut rt = runtime();
    rt.set_viewport((w, h), 1.0);
    frames(&mut rt, 2);
    rt
}

#[test]
fn a_low_window_folds_whole_tabs_under_more() {
    let usual = rail_tabs(&sized(1200.0, 800.0));
    assert_eq!(usual, ["Home", "DMs", "Activity", "Later", "Files", "More"]);
    let smallest = sized(732.0, 540.0);
    assert_eq!(rail_tabs(&smallest), ["Home", "DMs", "Activity", "More"]);
    assert_whole_tiles(&smallest, "the smallest window");
    let mut folds = std::collections::BTreeSet::new();
    let mut rt = sized(1200.0, 800.0);
    for h in (390..=800).rev().step_by(7) {
        rt.set_viewport((1200.0, h as f32), 1.0);
        frames(&mut rt, 2);
        assert_whole(&rt, &format!("{h}"));
        assert_whole_tiles(&rt, &format!("{h}"));
        let tabs = rail_tabs(&rt);
        assert!(
            tabs.starts_with(&["Home"]) && tabs.ends_with(&["More"]),
            "{h}"
        );
        folds.insert(tabs.len());
    }
    assert!(folds.len() > 3, "one tab at a time: {folds:?}");
    // The tiles give up their second row for Home and More.
    let low = sized(1200.0, 340.0);
    assert_eq!(rail_tabs(&low), ["Home", "More"]);
    assert_whole(&low, "340");
    // With no room for them even so the rail keeps every tab and scrolls.
    let short = sized(1200.0, 290.0);
    assert_eq!(rail_tabs(&short), usual);
    assert!(short.scroll_max_f64("rail-scroll").unwrap().1 > 1.0);
}

#[test]
fn a_folded_tab_is_in_the_more_menu_and_selects_more() {
    let mut rt = runtime();
    rt.click("rail-tile-Later");
    wait(&mut rt, "the Later list", |s| {
        let side = s.view_state().side.as_ref();
        matches!(side.map(|d| d.kind), Some(ViewKind::Later(_)))
    });
    frames(&mut rt, 30);
    let selected = |rt: &Runtime<State>, k: &str| {
        let label = find(rt, k).expect("tile").label;
        (rt.accessibility_tree().nodes.into_iter())
            .any(|(_, n)| n.is_selected() == Some(true) && n.label().map(str::to_owned) == label)
    };
    // Resizing lands at once: no tab is leaving or gliding a frame later.
    rt.set_viewport((1200.0, 440.0), 1.0);
    // One frame lays the window out, the next folds.
    frames(&mut rt, 2);
    let leaving: Vec<String> = (rt.elements().into_iter())
        .filter(|e| e.exiting && e.path.contains("/rail"))
        .map(|e| e.path)
        .collect();
    assert_eq!(leaving, Vec::<String>::new());
    let at = find(&rt, "rail-More").expect("More").rect;
    frames(&mut rt, 30);
    assert_eq!(find(&rt, "rail-More").expect("More").rect, at);
    assert_eq!(rail_tabs(&rt), ["Home", "DMs", "More"]);
    assert!(selected(&rt, "rail-tile-More"), "as for a hidden tab");
    rt.click("rail-tile-More");
    frames(&mut rt, 2);
    for key in ["more-activity", "more-later", "more-files"] {
        assert!(find(&rt, key).is_some(), "{key}");
    }
    assert!(find(&rt, "more-dms").is_none());
}
