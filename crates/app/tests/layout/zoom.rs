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
    let dir = std::env::temp_dir().join(format!("rs-zoom-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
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
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_failed_save_shows_a_toast() {
    // A file where the settings folder should be: every save fails.
    let dir = std::env::temp_dir().join(format!("rs-zoom-nosave-{}", std::process::id()));
    std::fs::write(&dir, "").unwrap();
    let mut state = support::demo_state();
    state.set_settings_dir(dir.clone());
    let mut rt = support::launch(state, false);

    key(&mut rt, Key::Command('='), Mods::CMD);
    support::wait(&mut rt, "the toast", |s| s.view_state().toast.is_some());
    let toast = rt.state.view_state().toast.as_ref().unwrap();
    assert_eq!(toast.text, "Couldn't save your settings.");
    assert_eq!(
        rt.state.zoom_percent(),
        110,
        "the change holds for this run"
    );
    std::fs::remove_file(&dir).unwrap();
}
