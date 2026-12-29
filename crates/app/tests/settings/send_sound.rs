//! Preferences > Notifications, the sound of a message going out. A recording player only.

use crate::support;

use rune::{Key, Mods, Runtime};
use rusty_slack::sound::RecordingPlayer;
use rusty_slack::ui::State;
use slack_core::{Settings, Sound};
use std::sync::Arc;
use support::{demo_state, launch, press, settle, type_text, wait, wait_synced};

/// Sends `text` from the message box and waits until Slack took it.
fn send(rt: &mut Runtime<State>, text: &str) {
    let rows = |s: &State| s.view_state().messages.len();
    let before = rows(&rt.state);
    rt.click("composer-input");
    type_text(rt, text);
    press(rt, Key::Enter, Mods::NONE);
    wait(rt, "the message", |s| {
        let last = s.view_state().messages.last();
        rows(s) > before && last.is_some_and(|m| m.local_id.is_none())
    });
}

#[test]
fn a_sent_message_is_heard_only_with_the_switch_on() {
    let (_tmp, dir) = support::scratch();
    let sounds = RecordingPlayer::default();
    let mut state = demo_state();
    state.load_settings(&dir);
    state.set_sound_player(Arc::new(sounds.clone()));
    let mut rt = launch(state, true);
    wait_synced(&mut rt);
    send(&mut rt, "quiet one");
    assert!(sounds.played().is_empty(), "off by default");

    press(&mut rt, Key::Command(','), Mods::CMD);
    settle(&mut rt);
    rt.click("prefs-nav-notifications");
    settle(&mut rt);
    for _ in 0..10 {
        rt.wheel(700.0, 400.0, -300.0);
        rt.frame(1.0 / 60.0);
    }
    settle(&mut rt);
    rt.click("notif-send-sound");
    settle(&mut rt);
    assert!(Settings::load(&dir).send_sound);
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);

    send(&mut rt, "heard one");
    assert_eq!(sounds.played(), [Sound::Pop]);
}
