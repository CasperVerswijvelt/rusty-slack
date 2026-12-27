//! Reduce Motion: the search menu with it, and where the setting reaches.

mod support;

use rune::{Key, Mods, Runtime};
use rusty_slack::ui::State;
use rusty_slack::ui::motion::Motion;
use support::{demo_runtime_keys, focused_key, has_key, info, press, settle, step, type_text};

const FRAME: f64 = 1.0 / 60.0;

fn rect(rt: &Runtime<State>, key: &str) -> [f32; 4] {
    info(rt, key)
        .unwrap_or_else(|| panic!("{key} not shown"))
        .rect
}

/// With Reduce Motion nothing travels: the two surfaces cross-fade, and the one that opens has
/// the focus and takes the keys at once.
#[test]
fn reduce_motion_opens_in_place_and_keeps_the_focus() {
    let mut rt = demo_runtime_keys();
    rt.set_system_reduced_motion(true);
    step(&mut rt, FRAME);
    let rest = rect(&rt, "search-box");
    press(&mut rt, Key::Command('k'), Mods::CMD);
    let open = rect(&rt, "search-box");
    type_text(&mut rt, "gr");
    settle(&mut rt);
    assert_eq!(
        rect(&rt, "search-box"),
        [open[0], open[1], open[2], rect(&rt, "search-box")[3]]
    );
    assert_eq!(focused_key(&rt).as_deref(), Some("search-field"));
    assert!(has_key(&rt, "search-menu"));
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);
    assert_eq!(rect(&rt, "search-box"), rest);
    assert!(!has_key(&rt, "search-menu"));
    assert_ne!(focused_key(&rt).as_deref(), Some("search-field"));
    // And a click on the bar.
    rt.click("search-box");
    type_text(&mut rt, "x");
    settle(&mut rt);
    assert_eq!(focused_key(&rt).as_deref(), Some("search-field"));
    assert!(has_key(&rt, "search-menu"));
}

/// With Reduce Motion, reaching the bar with the keys swaps its input for the panel's: the one
/// that goes must not end the menu it opened.
#[test]
fn reduce_motion_tab_or_f6_onto_the_bar_keeps_the_menu() {
    for key in [Key::Tab, Key::Function(6)] {
        let mut rt = demo_runtime_keys();
        rt.set_system_reduced_motion(true);
        step(&mut rt, FRAME);
        for _ in 0..100 {
            press(&mut rt, key.clone(), Mods::NONE);
            if has_key(&rt, "search-menu") {
                break;
            }
        }
        settle(&mut rt);
        assert!(has_key(&rt, "search-menu"), "{key:?}");
        assert_eq!(focused_key(&rt).as_deref(), Some("search-field"), "{key:?}");
        type_text(&mut rt, "gr");
        settle(&mut rt);
        assert_eq!(rt.state.search_text(), "gr", "{key:?}");
    }
}

/// Opens Preferences on Accessibility.
fn accessibility(rt: &mut Runtime<State>) {
    press(rt, Key::Command(','), Mods::CMD);
    rt.click("prefs-nav-accessibility");
    settle(rt);
}

#[test]
fn our_reduce_motion_switch_reaches_motion_and_rune() {
    let mut rt = demo_runtime_keys();
    accessibility(&mut rt);
    assert!(!Motion::reduced() && !rt.reduced_motion());
    rt.click("prefs-reduce-motion");
    settle(&mut rt);
    assert!(Motion::reduced() && rt.reduced_motion());
    rt.click("prefs-reduce-motion");
    settle(&mut rt);
    assert!(!Motion::reduced() && !rt.reduced_motion());
}

#[test]
fn the_system_setting_wins() {
    let mut rt = demo_runtime_keys();
    rt.set_system_reduced_motion(true);
    accessibility(&mut rt);
    assert!(Motion::reduced() && rt.reduced_motion());
    assert!(info(&rt, "prefs-reduce-motion").unwrap().disabled);
    assert!(has_key(&rt, "prefs-reduce-motion-note"));
}

/// Tests run as threads of one process: the setting of one must not reach another's window,
/// whose search field would lose the focus as its layer is swapped.
#[test]
fn a_window_on_another_thread_keeps_its_own_setting() {
    let _rt = demo_runtime_keys();
    let other = std::thread::spawn(|| {
        let mut other = demo_runtime_keys();
        other.set_system_reduced_motion(true);
        step(&mut other, FRAME);
        assert!(Motion::reduced() && Motion::system_reduced());
    });
    other.join().unwrap();
    assert!(!Motion::reduced() && !Motion::system_reduced());
}

/// The setting changes while the menu is open: it stays, with the focus and what was typed.
#[test]
fn a_change_of_the_setting_leaves_the_open_menu_alone() {
    for reduced in [true, false] {
        let mut rt = demo_runtime_keys();
        rt.set_system_reduced_motion(!reduced);
        step(&mut rt, FRAME);
        press(&mut rt, Key::Command('k'), Mods::CMD);
        type_text(&mut rt, "gr");
        settle(&mut rt);
        rt.set_system_reduced_motion(reduced);
        settle(&mut rt);
        assert_eq!(Motion::reduced(), reduced);
        assert!(has_key(&rt, "search-menu"), "to {reduced}");
        type_text(&mut rt, "e");
        settle(&mut rt);
        assert_eq!(focused_key(&rt).as_deref(), Some("search-field"));
        assert_eq!(rt.state.search_text(), "gre", "to {reduced}");
        press(&mut rt, Key::Escape, Mods::NONE);
        settle(&mut rt);
        assert!(!has_key(&rt, "search-menu"), "to {reduced}");
        assert_eq!(focused_key(&rt).as_deref(), Some("composer-input"));
    }
}
