//! Cmd+, Preferences: opens, applies and saves a pick. Headless, on demo data.

use rune::{Env, Key, KeyEvent, Mods, Runtime};
use rusty_slack::ui::{self, State};
use slack_core::{DemoWorkspace, Rgb, Settings, Source, ThemeId};

fn demo_runtime() -> Runtime<State> {
    let state = State::new(
        None,
        Some(Source::Demo {
            live: false,
            workspace: DemoWorkspace::Main,
        }),
        chrono_tz::Tz::UTC,
    );
    let mut rt = Runtime::new(state, ui::view, (1200.0, 800.0), Env::new(true, 1.0));
    rt.on_key = Some(ui::on_key);
    rt.frame(0.0);
    rt.frame(1.0 / 60.0);
    rt
}

fn key(rt: &mut Runtime<State>, key: Key, mods: Mods) {
    rt.key(KeyEvent { key, mods });
    rt.frame(1.0 / 60.0);
}

fn has_key(rt: &Runtime<State>, k: &str) -> bool {
    rt.elements()
        .into_iter()
        .any(|e| e.key.as_deref() == Some(k))
}

fn temp_dir(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("rs-prefs-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn cmd_comma_opens_prefs() {
    let mut rt = demo_runtime();
    assert!(!has_key(&rt, "prefs"));
    key(&mut rt, Key::Command(','), Mods::CMD);
    assert!(has_key(&rt, "prefs"));
    assert!(rt.state.overlay_open());
    key(&mut rt, Key::Escape, Mods::NONE);
    for _ in 0..20 {
        rt.frame(0.05);
    }
    assert!(!has_key(&rt, "prefs"), "Esc closed it");
    // A modal over it: Cmd+K does not open the switcher behind it.
    key(&mut rt, Key::Command(','), Mods::CMD);
    key(&mut rt, Key::Command('k'), Mods::CMD);
    assert!(!has_key(&rt, "quick-switcher"));
}

#[test]
fn cmd_comma_ignored_on_sign_in() {
    let state = State::new(None, None, chrono_tz::Tz::UTC);
    let mut rt = Runtime::new(state, ui::view, (1200.0, 800.0), Env::new(true, 1.0));
    rt.on_key = Some(ui::on_key);
    rt.frame(0.0);
    rt.frame(1.0 / 60.0);
    key(&mut rt, Key::Command(','), Mods::CMD);
    assert!(!rt.state.overlay_open());
    assert!(!has_key(&rt, "prefs"));
}

#[test]
fn picking_theme_saves_settings() {
    let dir = temp_dir("pick");
    let mut rt = demo_runtime();
    rt.state.set_settings_dir(dir.clone());
    key(&mut rt, Key::Command(','), Mods::CMD);

    rt.click("theme-jade");
    rt.frame(1.0 / 60.0);
    assert_eq!(Settings::load(&dir).theme, ThemeId::Jade);

    // A custom colour: the swatch sets theme and colour.
    rt.click("prefs-swatch-#1264a3");
    rt.frame(1.0 / 60.0);
    let s = Settings::load(&dir);
    assert_eq!(s.theme, ThemeId::Custom);
    assert_eq!(s.custom_sidebar, Some(Rgb(0x12, 0x64, 0xa3)));

    // Typed hex: a colour applies, bad text shows the error and saves nothing.
    rt.click("prefs-hex");
    key(&mut rt, Key::Text("zz".into()), Mods::NONE);
    assert!(has_key(&rt, "prefs-hex-error"));
    assert_eq!(Settings::load(&dir), s, "nothing saved for bad text");
    for _ in 0..9 {
        key(&mut rt, Key::Backspace, Mods::NONE);
    }
    key(&mut rt, Key::Text("#ff8800".into()), Mods::NONE);
    assert!(!has_key(&rt, "prefs-hex-error"));
    assert_eq!(
        Settings::load(&dir).custom_sidebar,
        Some(Rgb(0xff, 0x88, 0x00))
    );
    std::fs::remove_dir_all(&dir).unwrap();
}
