//! One title bar: which systems ask Rune for theirs, what drags, and that nothing lies under the
//! window buttons Rune draws.

use crate::support;
use rune::{Env, Key, Runtime};
use rusty_slack::ui::{self, State, theme};
use support::title_bar::{BUTTONS, assert_clear, rect, set_insets, smallest};
use support::windows::{self, in_window};
use support::{has_key, info, press, primary, settle};

#[test]
fn only_macos_keeps_its_own_title_bar() {
    assert!(theme::titlebar("macos").is_none());
    for os in ["linux", "windows"] {
        let bar = theme::titlebar(os).expect("its own");
        assert_eq!(bar.height(), theme::TITLE_BAR_H);
        assert!(bar.has_own_frame());
    }
}

#[test]
fn the_sign_in_screen_has_a_drag_band_off_macos() {
    for (os, band) in [("linux", true), ("windows", true), ("macos", false)] {
        let mut state = State::new(None, None, chrono_tz::Tz::UTC);
        state.draw_as(os);
        let mut rt = Runtime::new(state, ui::view, (800.0, 600.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt.frame(0.5);
        assert_eq!(has_key(&rt, "drag-band"), band, "{os}");
        if band {
            let [x, y, w, h] = rect(&rt, "drag-band");
            assert_eq!([x, y, w, h], [0.0, 0.0, 800.0, theme::TITLE_BAR_H]);
        }
    }
}

#[test]
fn a_conversation_window_keeps_its_name_clear_of_both_ends() {
    let mut rt = windows::launch();
    rt.state.draw_as("linux");
    let key = windows::open(&mut rt, "CDEMORND");
    for (leading, trailing) in [(0.0, BUTTONS), (90.0, 0.0)] {
        in_window(&mut rt, &key, |w| {
            set_insets(w, leading, trailing);
            let bar = rect(w, "title-bar");
            let name = info(w, "window-name").expect("the name").rect;
            let side = leading.max(trailing);
            assert!(
                name[0] >= side && name[0] + name[2] <= bar[2] - side,
                "{name:?}"
            );
            let off = name[0] + name[2] / 2.0 - bar[2] / 2.0;
            assert!(off.abs() < 1.0, "centred: {off}");
        });
    }
}

#[test]
fn no_dialog_control_lies_under_the_window_buttons() {
    for zoom in [100, 200] {
        let window_w = 732.0 * f32::from(zoom) / 100.0;
        for (what, key, dialog) in [
            ("preferences", ',', "prefs-nav-messages"),
            ("shortcuts", '/', "shortcuts"),
        ] {
            let mut rt = smallest("windows", zoom);
            set_insets(&mut rt, 0.0, BUTTONS);
            press(&mut rt, Key::Command(key), primary());
            settle(&mut rt);
            assert!(has_key(&rt, dialog), "{what} did not open");
            assert_clear(&rt, window_w, BUTTONS, what);
        }
    }
}
