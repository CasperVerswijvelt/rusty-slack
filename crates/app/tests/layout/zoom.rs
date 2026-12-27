//! Zoom keys step through `ZOOM_STEPS` and save the settings file. Headless, on demo data.

use crate::support;

use rune::{Env, Key, KeyEvent, Mods, Runtime};
use rusty_slack::ui::{self, State};
use slack_core::{DemoWorkspace, Settings, Source};

fn key(rt: &mut Runtime<State>, key: Key, mods: Mods) {
    rt.key(KeyEvent { key, mods });
    rt.frame(1.0 / 60.0);
}

#[test]
fn zoom_steps_and_saves() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().to_path_buf();
    let mut state = State::new(
        None,
        Some(Source::Demo {
            live: false,
            workspace: DemoWorkspace::Main,
        }),
        chrono_tz::Tz::UTC,
    );
    state.set_settings_dir(dir.clone());
    let mut rt = Runtime::new(state, ui::view, (1200.0, 800.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.zoom_percent(), 100);

    key(&mut rt, Key::Command('='), Mods::CMD);
    assert_eq!(rt.state.zoom_percent(), 110);
    assert_eq!(Settings::load(&dir).zoom_percent, 110);

    key(&mut rt, Key::Command('+'), Mods::CMD);
    assert_eq!(rt.state.zoom_percent(), 125);

    key(&mut rt, Key::Command('-'), Mods::CMD);
    key(&mut rt, Key::Command('-'), Mods::CMD);
    key(&mut rt, Key::Command('-'), Mods::CMD);
    assert_eq!(rt.state.zoom_percent(), 90);
    assert_eq!(Settings::load(&dir).zoom_percent, 90);

    key(&mut rt, Key::Command('0'), Mods::CMD);
    assert_eq!(rt.state.zoom_percent(), 100);
    assert_eq!(Settings::load(&dir).zoom_percent, 100);
}

#[test]
fn a_failed_save_shows_a_toast() {
    // A file where the settings folder should be: every save fails.
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("settings");
    std::fs::write(&dir, "").unwrap();
    let mut state = support::demo_state();
    state.set_settings_dir(dir.clone());
    let mut rt = support::launch(state, false);

    key(&mut rt, Key::Command('='), Mods::CMD);
    // Not `wait`: a slow core lets the toast time out while it settles.
    support::wait_state(&mut rt.state, "the toast", |s| {
        s.view_state().toast.is_some()
    });
    let toast = rt.state.view_state().toast.as_ref().unwrap();
    assert_eq!(toast.text, "Couldn't save your settings. Try again.");
    assert_eq!(
        rt.state.zoom_percent(),
        110,
        "the change holds for this run"
    );
}

#[test]
fn the_system_text_size_joins_the_zoom_and_is_not_saved() {
    let (_tmp, dir) = support::scratch();
    let mut state = support::demo_state();
    state.set_settings_dir(dir.clone());
    let mut rt = support::launch(state, false);
    rt.set_system_text_scale(1.5);
    support::settle(&mut rt);
    assert!((rt.zoom() - 1.5).abs() < 0.001, "{}", rt.zoom());

    // A zoom step multiplies with it.
    key(&mut rt, Key::Command('='), Mods::CMD);
    support::settle(&mut rt);
    assert!((rt.zoom() - 1.65).abs() < 0.001, "{}", rt.zoom());
    assert_eq!(
        Settings::load(&dir).zoom_percent,
        110,
        "only the choice is saved"
    );
}
