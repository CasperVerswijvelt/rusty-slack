//! Preferences > Notifications, "On this computer". A recording player only: nothing sounds.

use crate::support;

use rune::{Key, Mods, Runtime};
use rusty_slack::sound::RecordingPlayer;
use rusty_slack::ui::State;
use slack_core::{NotifyChoices, Settings, Sound};
use std::path::Path;
use std::sync::Arc;
use support::{demo_state, info, launch, press, settle, wait, wait_synced};

fn pane(dir: &Path, sounds: &RecordingPlayer) -> Runtime<State> {
    let mut state = demo_state();
    state.load_settings(dir);
    state.set_sound_player(Arc::new(sounds.clone()));
    let mut rt = launch(state, true);
    wait_synced(&mut rt);
    press(&mut rt, Key::Command(','), Mods::CMD);
    settle(&mut rt);
    rt.click("prefs-nav-notifications");
    settle(&mut rt);
    // To the bottom, where the section is.
    for _ in 0..10 {
        rt.wheel(700.0, 400.0, -300.0);
        rt.frame(1.0 / 60.0);
    }
    settle(&mut rt);
    rt
}

fn pick(rt: &mut Runtime<State>, menu: &str, sound: &str) {
    rt.click(menu);
    settle(rt);
    rt.click(&format!("{menu}-{sound}"));
    settle(rt);
}

fn saved(dir: &Path) -> NotifyChoices {
    Settings::load(dir).notifications
}

#[test]
fn picking_one_of_ours_saves_it_and_plays_it_once() {
    let (_tmp, dir) = support::scratch();
    let sounds = RecordingPlayer::default();
    let mut rt = pane(&dir, &sounds);
    pick(&mut rt, "here-sound-direct", "ping");
    assert_eq!(saved(&dir).sounds.direct, Sound::Ping);
    assert_eq!(sounds.played(), [Sound::Ping]);
    pick(&mut rt, "here-sound-mention", "none");
    pick(&mut rt, "here-sound-direct", "system-default");
    let got = saved(&dir).sounds;
    assert_eq!((got.direct, got.mention), (Sound::System, Sound::None));
    assert_eq!(sounds.played(), [Sound::Ping], "nothing of ours to play");
}

#[test]
fn the_vip_sound_is_the_kinds_own_until_one_is_picked() {
    let (_tmp, dir) = support::scratch();
    let sounds = RecordingPlayer::default();
    let mut rt = pane(&dir, &sounds);
    let said = |rt: &Runtime<State>| info(rt, "here-sound-vip").and_then(|e| e.label);
    let same = "Same as other messages, Notification sound (VIP messages only)";
    assert_eq!(said(&rt).as_deref(), Some(same));
    pick(&mut rt, "here-sound-vip", "chime");
    assert_eq!(saved(&dir).sounds.vip, Some(Sound::Chime));
    assert_eq!(sounds.played(), [Sound::Chime]);
    pick(&mut rt, "here-sound-vip", "none");
    assert_eq!(saved(&dir).sounds.vip, Some(Sound::None));
    pick(&mut rt, "here-sound-vip", "same");
    assert_eq!(saved(&dir).sounds.vip, None);
    assert_eq!(sounds.played(), [Sound::Chime]);
}

#[test]
fn the_switches_are_saved() {
    let (_tmp, dir) = support::scratch();
    let mut rt = pane(&dir, &RecordingPlayer::default());
    rt.click("here-thread-replies");
    settle(&mut rt);
    rt.click("here-show-text");
    settle(&mut rt);
    rt.click("here-focused-sound");
    settle(&mut rt);
    let got = saved(&dir);
    assert_eq!((got.thread_replies, got.show_text), (false, false));
    assert!(got.focused_sound);
}

#[test]
fn what_slack_turned_off_is_drawn_disabled() {
    let (_tmp, dir) = support::scratch();
    let mut rt = pane(&dir, &RecordingPlayer::default());
    let off = |rt: &Runtime<State>, k: &str| info(rt, k).expect(k).disabled;
    let menus = [
        "here-sound-direct",
        "here-sound-mention",
        "here-sound-other",
        "here-sound-vip",
    ];
    assert!(!off(&rt, "here-thread-replies"));
    assert!(menus.iter().all(|k| !off(&rt, k)));

    rt.click("notif-mute-sounds");
    wait(&mut rt, "muted", |s| s.view_state().notify_pane.mute_sounds);
    assert!(menus.iter().all(|k| off(&rt, k)));
    assert!(off(&rt, "here-focused-sound"));
    assert!(!off(&rt, "here-thread-replies"));

    // The demo cannot change Slack's thread preference: a view that says so.
    let mut view = rt.state.view_state().clone();
    view.notify_pane.threads_off = true;
    rt.update(|s, tx| s.wake_with(view, tx));
    settle(&mut rt);
    assert!(off(&rt, "here-thread-replies"));
    assert!(!off(&rt, "here-show-text"));
}
