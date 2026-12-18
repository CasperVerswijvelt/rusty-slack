//! The Cmd+K "Jump to..." modal. Headless, on demo data.

use rune::{Env, Key, KeyEvent, Mods, Runtime};
use rusty_slack::ui::{self, State};
use slack_core::Source;
use std::time::{Duration, Instant};

fn demo_runtime() -> Runtime<State> {
    let state = State::new(None, Some(Source::Demo { live: false }), chrono_tz::Tz::UTC);
    let mut rt = Runtime::new(state, ui::view, (1200.0, 800.0), Env::new(true, 1.0));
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

fn focused_key(rt: &Runtime<State>) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|e| e.focused)
        .and_then(|e| e.key)
}

#[test]
fn switcher_opens_with_cmd_k_in_composer() {
    let mut rt = demo_runtime();
    assert_eq!(focused_key(&rt).as_deref(), Some("composer-input"));
    assert!(!has_key(&rt, "quick-switcher"));
    key(&mut rt, Key::Command('k'), Mods::CMD);
    assert!(has_key(&rt, "quick-switcher"));
    assert_eq!(focused_key(&rt).as_deref(), Some("quick-switcher-input"));
}

#[test]
fn switcher_enter_opens_conversation() {
    let mut rt = demo_runtime();
    key(&mut rt, Key::Command('k'), Mods::CMD);
    key(&mut rt, Key::Text("engi".into()), Mods::NONE);
    assert!(has_key(&rt, "jump-CDEMOENG"));
    key(&mut rt, Key::Enter, Mods::NONE);
    let deadline = Instant::now() + Duration::from_secs(10);
    while rt.state.view_state().selected.as_deref() != Some("CDEMOENG") {
        assert!(Instant::now() < deadline, "timed out opening the channel");
        std::thread::sleep(Duration::from_millis(10));
        rt.state.refresh();
    }
    for _ in 0..20 {
        rt.frame(0.05);
    }
    assert!(!has_key(&rt, "quick-switcher"), "the modal closed");
}

#[test]
fn switcher_esc_closes() {
    let mut rt = demo_runtime();
    key(&mut rt, Key::Command('k'), Mods::CMD);
    assert!(has_key(&rt, "quick-switcher"));
    key(&mut rt, Key::Escape, Mods::NONE);
    for _ in 0..20 {
        rt.frame(0.05);
    }
    assert!(!has_key(&rt, "quick-switcher"));
}
