//! The Cmd+K "Jump to..." modal. Headless, on demo data.

use rune::{Env, Key, KeyEvent, Mods, Runtime};
use rusty_slack::ui::{self, State};
use slack_core::{DemoWorkspace, Source};
use std::time::{Duration, Instant};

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

fn open_demo_channel_id(rt: &Runtime<State>) -> String {
    rt.state
        .view_state()
        .selected
        .clone()
        .expect("a conversation is open")
}

#[test]
fn cmd_k_works_with_nothing_focused() {
    let mut rt = demo_runtime();
    // What Rune's host does: the app's `on_key` sees every key nothing focused handled.
    rt.on_key = Some(ui::on_key);
    rt.click("title-drag");
    rt.frame(1.0 / 60.0);
    assert_eq!(focused_key(&rt), None, "nothing has focus");
    key(&mut rt, Key::Command('k'), Mods::CMD);
    assert!(has_key(&rt, "quick-switcher"));
    key(&mut rt, Key::Escape, Mods::NONE);
    for _ in 0..20 {
        rt.frame(0.05);
    }
    assert_eq!(focused_key(&rt).as_deref(), Some("composer-input"));
    rt.click("title-drag");
    key(&mut rt, Key::Command('='), Mods::CMD);
    assert_eq!(rt.state.zoom_percent(), 110);
}

#[test]
fn jump_to_open_conversation_refocuses_composer() {
    let mut rt = demo_runtime();
    let open = open_demo_channel_id(&rt);
    key(&mut rt, Key::Command('k'), Mods::CMD);
    assert!(has_key(&rt, &format!("jump-{open}")));
    rt.click(&format!("jump-{open}"));
    for _ in 0..20 {
        rt.frame(0.05);
    }
    assert!(!has_key(&rt, "quick-switcher"));
    assert_eq!(focused_key(&rt).as_deref(), Some("composer-input"));
}

#[test]
fn cmd_k_ignored_while_delete_confirm_open() {
    let mut rt = demo_runtime();
    rt.on_key = Some(ui::on_key);
    let mut ts = String::new();
    rt.state.edit_view(|v| {
        let m = std::sync::Arc::make_mut(v.messages.last_mut().expect("a message"));
        m.is_own = true;
        ts = m.ts.clone();
    });
    rt.invalidate();
    rt.frame(1.0 / 60.0);
    rt.frame(1.0 / 60.0);
    let r = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(ts.as_str()))
        .expect("row")
        .rect;
    rt.pointer_move(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    rt.frame(1.0 / 60.0);
    rt.click(&format!("more-{ts}"));
    rt.click("menu-delete");
    rt.frame(1.0 / 60.0);
    assert!(has_key(&rt, "delete-confirm"), "the confirm is open");
    key(&mut rt, Key::Command('k'), Mods::CMD);
    assert!(!has_key(&rt, "quick-switcher"));
    assert!(has_key(&rt, "delete-confirm"));
}

#[test]
fn cmd_k_ignored_on_sign_in() {
    let state = State::new(None, None, chrono_tz::Tz::UTC);
    let mut rt = Runtime::new(state, ui::view, (1200.0, 800.0), Env::new(true, 1.0));
    rt.on_key = Some(ui::on_key);
    rt.frame(0.0);
    rt.frame(1.0 / 60.0);
    key(&mut rt, Key::Command('k'), Mods::CMD);
    assert!(!rt.state.overlay_open(), "no switcher state on sign-in");
    assert!(!has_key(&rt, "quick-switcher"));
}

#[test]
fn switcher_closed_after_session_expires() {
    let mut rt = demo_runtime();
    rt.on_key = Some(ui::on_key);
    key(&mut rt, Key::Command('k'), Mods::CMD);
    assert!(rt.state.overlay_open());
    let ready = std::sync::Arc::new(rt.state.view_state().clone());
    let mut out = rt.state.view_state().clone();
    out.status = slack_core::Status::SignedOut { by_user: false };
    rt.state.publish_view(std::sync::Arc::new(out));
    assert!(!rt.state.overlay_open(), "closed when sign-in takes over");
    // Signing in again must not bring the old switcher back.
    rt.state.publish_view(ready);
    assert!(!rt.state.overlay_open());
}
