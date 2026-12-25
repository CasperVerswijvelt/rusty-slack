//! A toast while a dialog is open: drawn once, over the dialog and its scrim.

use crate::support;
use rune::{Env, Key, Mods, Runtime};
use rusty_slack::ui::{self, State};
use slack_core::{Command, Toast};
use support::{demo_state, has_key, info, press, settle, topmost_in, wait};

/// The smallest window and the usual one.
const SIZES: [(f32, f32); 2] = [(732.0, 540.0), (1200.0, 800.0)];

fn launch(state: State, size: (f32, f32)) -> Runtime<State> {
    let mut rt = Runtime::new(state, ui::view, size, Env::new(true, 1.0));
    rt.on_key = Some(ui::on_key);
    rt.frame(0.0);
    rt.frame(1.0 / 60.0);
    rt
}

/// The pill `key` is drawn exactly once, fading copies included, and nothing covers it.
fn assert_on_top(rt: &Runtime<State>, key: &str) {
    let drawn = rt
        .elements()
        .into_iter()
        .filter(|e| e.key.as_deref() == Some(key))
        .count();
    assert_eq!(drawn, 1, "{key}");
    let r = info(rt, key).expect(key).rect;
    for fx in [0.1, 0.5, 0.9] {
        let (x, y) = (r[0] + r[2] * fx, r[1] + r[3] / 2.0);
        assert!(topmost_in(rt, x, y, key), "{key} covered at {x},{y}");
    }
}

#[test]
fn a_failed_save_in_preferences_shows_over_the_dialog() {
    for size in SIZES {
        // A file where the settings folder should be: every save fails.
        let dir =
            std::env::temp_dir().join(format!("rs-toast-nosave-{}-{}", std::process::id(), size.0));
        std::fs::write(&dir, "").unwrap();
        let mut state = demo_state();
        state.set_settings_dir(dir.clone());
        let mut rt = launch(state, size);
        press(&mut rt, Key::Command(','), Mods::CMD);
        settle(&mut rt);
        press(&mut rt, Key::Command('='), Mods::CMD);
        wait(&mut rt, "the toast", |s| s.view_state().toast.is_some());
        assert!(has_key(&rt, "prefs"));
        let seq = rt.state.view_state().toast.as_ref().unwrap().seq;
        assert_on_top(&rt, &format!("toast-{seq}"));
        std::fs::remove_file(&dir).unwrap();
    }
}

#[test]
fn a_toast_moves_over_a_dialog_and_back_without_a_second_copy() {
    let mut rt = launch(demo_state(), SIZES[0]);
    rt.state.edit_view(|v| {
        v.toast = Some(Toast {
            text: "Moved to Later".into(),
            undo: Some(Command::CloseProfile),
            label: "Undo".into(),
            seq: 1,
        })
    });
    rt.invalidate();
    settle(&mut rt);
    let in_pane = info(&rt, "toast-1").expect("toast").rect;

    press(&mut rt, Key::Command(','), Mods::CMD);
    // The first frame of the dialog: no copy left fading in the pane.
    assert_on_top(&rt, "toast-1");
    settle(&mut rt);
    assert_on_top(&rt, "toast-1");
    // The dialog takes every press, so no action is offered over it.
    assert!(!has_key(&rt, "toast-undo"));

    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);
    assert_on_top(&rt, "toast-1");
    assert_eq!(info(&rt, "toast-1").expect("toast").rect, in_pane);
    rt.click("toast-undo");
    assert_eq!(
        rt.state.sent_commands().last(),
        Some(&Command::CloseProfile)
    );
}
