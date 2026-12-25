//! The theme offered under a message. Headless, demo.

use crate::support;
use rune::{Key, Mods};
use slack_core::{Rgb, Settings, ThemeId};
use support::{demo_state, has_key, info, launch, press, settle, wait};

const RELEASES: &str = "CDEMOREL";

#[test]
fn theme_applies_only_on_click() {
    let dir = std::env::temp_dir().join(format!("rs-theme-message-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut state = demo_state();
    state.set_settings_dir(dir.clone());
    state.open_channel(RELEASES);
    let mut rt = launch(state, true);
    wait(&mut rt, "the theme message", |s| {
        s.view_state().messages.iter().any(|m| m.theme.is_some())
    });
    let mut messages = rt.state.view_state().messages.iter();
    let ts = messages
        .find(|m| m.theme.is_some())
        .expect("the demo has a theme")
        .ts
        .clone();
    let button = format!("theme-offer-apply-{ts}");
    assert!(has_key(&rt, &button));
    assert_eq!(
        Settings::load(&dir),
        Settings::default(),
        "seen, not applied"
    );

    rt.click(&button);
    settle(&mut rt);
    let choice = Settings::load(&dir).shared_theme;
    assert_eq!(choice.theme, ThemeId::Custom);
    let custom = choice.custom.expect("custom");
    assert_eq!(custom.navigation, Rgb(0x14, 0x34, 0x2b));
    wait(&mut rt, "the toast", |s| {
        let toast = &s.view_state().toast;
        format!("{toast:?}").contains("Theme applied")
    });

    // Focused, Return and Space press it too.
    assert!(info(&rt, &button).expect("button").focused);
    for key in [Key::Enter, space()] {
        let _ = std::fs::remove_file(dir.join("settings.json"));
        press(&mut rt, key, Mods::NONE);
        settle(&mut rt);
        assert!(dir.join("settings.json").exists());
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_failed_save_does_not_say_applied() {
    // A file where the settings directory should be.
    let file = std::env::temp_dir().join(format!("rs-theme-unsaved-{}", std::process::id()));
    std::fs::write(&file, "").unwrap();
    let mut state = demo_state();
    state.set_settings_dir(file.clone());
    state.open_channel(RELEASES);
    let mut rt = launch(state, true);
    wait(&mut rt, "the theme message", |s| {
        s.view_state().messages.iter().any(|m| m.theme.is_some())
    });
    let mut messages = rt.state.view_state().messages.iter();
    let ts = messages.find(|m| m.theme.is_some()).unwrap().ts.clone();
    rt.click(&format!("theme-offer-apply-{ts}"));
    wait(&mut rt, "the save error", |s| {
        format!("{:?}", s.view_state().toast).contains("save your settings")
    });
    std::fs::remove_file(&file).unwrap();
}

fn space() -> Key {
    Key::Text(" ".into())
}
