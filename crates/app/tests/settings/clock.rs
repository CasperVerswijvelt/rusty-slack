//! Preferences > Messages: the 24-hour clock switch and the name form. Headless, on demo data.

use crate::support;
use rune::{Key, Mods, Runtime};
use rusty_slack::ui::State;
use slack_core::{HourClock, NameForm, Settings};
use support::{demo_runtime_keys, has_text, press, settle, wait};

fn twelve(label: &str) -> bool {
    label.ends_with(" AM") || label.ends_with(" PM")
}

/// Whether every open message of workspace `team` is timed on the 12-hour clock (or not).
fn timed(state: &State, team: &str, clock12: bool) -> bool {
    state.view_in(team).is_some_and(|v| {
        !v.messages.is_empty() && v.messages.iter().all(|m| twelve(&m.time_label) == clock12)
    })
}

/// The time of the newest message with a header is on screen.
fn shown(rt: &Runtime<State>) -> bool {
    let messages = &rt.state.view_state().messages;
    let header = messages.iter().rev().find(|m| m.show_header).unwrap();
    let time = header.time_label.clone();
    has_text(rt, &time)
}

#[test]
fn the_switch_saves_and_relabels_every_workspace_live() {
    let dir = std::env::temp_dir().join(format!("rs-clock-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut rt = demo_runtime_keys();
    rt.state.set_settings_dir(dir.clone());
    rt.state.add_second_demo();
    let teams = ["TDEMO", "TDEMO2"];
    wait(&mut rt, "24-hour rows", |s| {
        teams.iter().all(|t| timed(s, t, false))
    });
    assert!(shown(&rt));

    press(&mut rt, Key::Command(','), Mods::CMD);
    settle(&mut rt);
    rt.click("prefs-nav-messages");
    settle(&mut rt);
    rt.click("prefs-clock");
    assert_eq!(Settings::load(&dir).clock, HourClock::Twelve);
    wait(&mut rt, "12-hour rows", |s| {
        teams.iter().all(|t| timed(s, t, true))
    });
    assert!(shown(&rt), "the open conversation was not redrawn");

    rt.click("prefs-clock");
    assert_eq!(Settings::load(&dir).clock, HourClock::TwentyFour);
    wait(&mut rt, "24-hour rows again", |s| {
        teams.iter().all(|t| timed(s, t, false))
    });
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Whether workspace `team` shows someone by `name` on a message.
fn written(state: &State, team: &str, name: &str) -> bool {
    state
        .view_in(team)
        .is_some_and(|v| v.messages.iter().any(|m| m.author == name))
}

#[test]
fn the_name_radio_saves_and_renames_live() {
    let dir = std::env::temp_dir().join(format!("rs-names-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut rt = demo_runtime_keys();
    rt.state.set_settings_dir(dir.clone());
    wait(&mut rt, "display names", |s| written(s, "TDEMO", "ada"));

    press(&mut rt, Key::Command(','), Mods::CMD);
    settle(&mut rt);
    rt.click("prefs-nav-messages");
    settle(&mut rt);
    rt.click("prefs-names-full");
    assert_eq!(Settings::load(&dir).names, NameForm::Full);
    wait(&mut rt, "full names", |s| {
        written(s, "TDEMO", "Ada Lovelace") && !written(s, "TDEMO", "ada")
    });

    rt.click("prefs-names-display");
    assert_eq!(Settings::load(&dir).names, NameForm::Display);
    wait(&mut rt, "display names again", |s| {
        written(s, "TDEMO", "ada")
    });
    std::fs::remove_dir_all(&dir).unwrap();
}
