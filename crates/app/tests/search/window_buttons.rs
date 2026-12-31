//! The history buttons, the search field and its open panel keep clear of the window buttons
//! drawn over the title bar off macOS.

use crate::support;
use rune::{Key, Runtime};
use rusty_slack::ui::{State, theme::CHROME_FRAME};
use support::title_bar::{BUTTONS, ends, rect, set_insets, sized, smallest};
use support::{press, primary, settle};

fn open_menu(rt: &mut Runtime<State>) {
    press(rt, Key::Command('k'), primary());
    settle(rt);
}

#[test]
fn the_bar_ends_before_the_window_buttons() {
    for os in ["windows", "linux"] {
        for zoom in [100, 200] {
            let mut rt = smallest(os, zoom);
            let window_w = 732.0 * f32::from(zoom) / 100.0;
            set_insets(&mut rt, 0.0, BUTTONS);
            let (_, end) = ends(&rt, window_w, 0.0, BUTTONS);
            for key in ["search-box", "search-field", "nav-recent", "title-drag"] {
                let [x, _, w, _] = rect(&rt, key);
                assert!(
                    x + w <= end + 0.5,
                    "{os} {zoom}: {key} ends {} past {end}",
                    x + w
                );
            }
            let bar = rect(&rt, "title-bar");
            open_menu(&mut rt);
            let [x, y, w, _] = rect(&rt, "search-box");
            assert!(
                x + w <= end + 0.5 || y >= bar[3] - 0.5,
                "{os} {zoom}: the panel at {x},{y} of {w} reaches under a button from {end}"
            );
        }
    }
}

#[test]
fn a_wide_window_keeps_the_panel_over_the_bar() {
    let mut rt = sized("windows", 100, (1400.0, 800.0));
    set_insets(&mut rt, 0.0, BUTTONS);
    open_menu(&mut rt);
    assert!(rect(&rt, "search-box")[1] < rect(&rt, "title-bar")[3]);
}

#[test]
fn the_history_buttons_start_after_buttons_on_the_left() {
    for zoom in [100, 200] {
        let mut rt = smallest("linux", zoom);
        set_insets(&mut rt, 90.0, 0.0);
        let window_w = 732.0 * f32::from(zoom) / 100.0;
        let (start, _) = ends(&rt, window_w, 90.0, 0.0);
        let back = rect(&rt, "nav-back")[0];
        assert!(
            (back - start - CHROME_FRAME).abs() < 0.5,
            "{zoom}: {back} {start}"
        );
        open_menu(&mut rt);
        let [x, y, ..] = rect(&rt, "search-box");
        assert!(
            x >= start || y >= rect(&rt, "title-bar")[3] - 0.5,
            "{x},{y}"
        );
    }
}

#[test]
fn only_macos_keeps_room_left_without_window_buttons() {
    for (os, at) in [
        ("linux", CHROME_FRAME),
        ("windows", CHROME_FRAME),
        ("macos", 105.0),
    ] {
        let rt = sized(os, 100, (1200.0, 800.0));
        assert_eq!(rect(&rt, "nav-back")[0], at, "{os}");
    }
}
