//! The rail with icons only: its menu, the Preferences switch and what the items still say.
//! Headless, on the demo workspace.

use crate::support;
use rune::{Key, Mods, Runtime};
use rusty_slack::ui::State;
use slack_core::Settings;
use support::{demo_state, has_text, info, launch, press, settle, wait_synced};

fn right_click(rt: &mut Runtime<State>, key: &str) {
    let r = info(rt, key).unwrap_or_else(|| panic!("{key}")).rect;
    let (x, y) = (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    rt.pointer_move(x, y);
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    rt.frame(1.0 / 60.0);
    settle(rt);
}

#[test]
fn the_rail_menu_and_preferences_take_the_captions_away() {
    let (_tmp, dir) = support::scratch();
    let mut state = demo_state();
    state.load_settings(&dir);
    let mut rt = launch(state, true);
    wait_synced(&mut rt);
    let pitch = |rt: &Runtime<State>| info(rt, "rail-Home").expect("Home").rect[3];
    let labelled = pitch(&rt);
    assert!(has_text(&rt, "Home"));

    right_click(&mut rt, "rail-tile-Home");
    rt.click("rail-menu-icons");
    settle(&mut rt);
    assert!(Settings::load(&dir).rail_icons_only);
    assert!(!has_text(&rt, "Home"), "no caption");
    assert!(pitch(&rt) < labelled);
    let tile = info(&rt, "rail-tile-DMs").expect("DMs").rect;
    assert!(tile[2] >= 24.0 && tile[3] >= 24.0, "{tile:?}");

    // The menu key opens it too, and leads to Preferences.
    support::arrow_to(&mut rt, "/rail/", "rail-tile-DMs");
    press(&mut rt, Key::ContextMenu, Mods::NONE);
    settle(&mut rt);
    rt.click("rail-menu-prefs");
    settle(&mut rt);
    rt.click("prefs-rail-icons");
    settle(&mut rt);
    assert!(!Settings::load(&dir).rail_icons_only);
    assert!(has_text(&rt, "Home"));
}
