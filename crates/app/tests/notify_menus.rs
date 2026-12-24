//! The channel bell menu, the workspace menu's away and Pause notifications rows, and the zzz
//! badge (phase 8 T11a).
//! Headless, on the main demo.

mod support;
use rune::Runtime;
use rusty_slack::ui::State;
use slack_core::{Availability, Command, Level, PauseFor, Presence, TempMuteFor};
use support::{count, demo_runtime_keys, has_key, has_text, info, settle, wait};

/// `#random`: the demo's mentions level, not muted.
const RANDOM: &str = "CDEMORND";

fn ready() -> Runtime<State> {
    let mut rt = demo_runtime_keys();
    wait(&mut rt, "sections", |s| s.view_state().sections_editable);
    rt.click(RANDOM);
    wait(&mut rt, "the bell", |s| {
        s.view_state().selected.as_deref() == Some(RANDOM) && s.view_state().bell.is_some()
    });
    rt
}

fn open_bell(rt: &mut Runtime<State>) {
    rt.click("header-bell");
    assert!(has_key(rt, "bell-menu"));
}

/// The workspace menu's Pause notifications, then its rows.
fn open_pause(rt: &mut Runtime<State>) {
    let tile = format!("workspace-tile-{}", rt.state.view_state().team_id);
    rt.click(&tile);
    rt.click("workspace-menu-pause");
    assert!(has_key(rt, "pause-menu"));
}

fn pause_thirty(rt: &mut Runtime<State>) {
    open_pause(rt);
    rt.click("pause-0");
    wait(rt, "the pause", |s| s.view_state().dnd_badge);
}

#[test]
fn bell_menu_sets_level() {
    let mut rt = ready();
    open_bell(&mut rt);
    assert!(has_text(&rt, "Notify you about…"));
    rt.click("bell-all");
    assert_eq!(
        rt.state.sent_commands().last(),
        Some(&Command::SetChannelLevel {
            channel: RANDOM.into(),
            level: Level::Everything
        })
    );
    assert!(!has_key(&rt, "bell-menu"), "picking closes the menu");
}

#[test]
fn mute_and_hide_mutes() {
    let mut rt = ready();
    open_bell(&mut rt);
    rt.click("bell-mute");
    assert_eq!(
        rt.state.sent_commands().last(),
        Some(&Command::SetMuted {
            channel: RANDOM.into(),
            muted: true
        })
    );
}

#[test]
fn temporarily_mute_one_hour() {
    let mut rt = ready();
    open_bell(&mut rt);
    rt.click("bell-more");
    assert!(has_key(&rt, "bell-edit-prefs"));
    rt.click("bell-temp-0");
    assert_eq!(
        rt.state.sent_commands().last(),
        Some(&Command::TempMute {
            channel: RANDOM.into(),
            mute: TempMuteFor::OneHour
        })
    );
    wait(&mut rt, "the toast", |s| s.view_state().toast.is_some());
    assert!(has_key(&rt, "toast-undo"));
    rt.click("toast-undo");
    assert_eq!(
        rt.state.sent_commands().last(),
        Some(&Command::TempMute {
            channel: RANDOM.into(),
            mute: TempMuteFor::At(0)
        })
    );
}

#[test]
fn away_item_follows_the_state_and_sets_the_other() {
    let mut rt = ready();
    wait(&mut rt, "your presence", |s| {
        s.view_state().self_presence.is_some()
    });
    let tile = format!("workspace-tile-{}", rt.state.view_state().team_id);
    for (label, word, away, dot) in [
        ("Set yourself as away", "Active", true, Presence::Away),
        ("Set yourself as active", "Away", false, Presence::Active),
    ] {
        rt.click(&tile);
        assert!(has_text(&rt, label), "{label}");
        assert!(has_text(&rt, word), "{word}");
        rt.click("workspace-menu-away");
        assert!(!has_key(&rt, "workspace-menu"), "picking closes the menu");
        assert_eq!(
            rt.state.sent_commands().last(),
            Some(&Command::Availability(Availability::SetPresence { away }))
        );
        wait(&mut rt, "the change", |s| {
            let v = s.view_state();
            v.self_away == away && v.self_presence == Some(dot)
        });
    }
}

#[test]
fn pause_thirty_minutes_snoozes() {
    let mut rt = ready();
    pause_thirty(&mut rt);
    assert_eq!(
        rt.state.sent_commands().last(),
        Some(&Command::Snooze {
            pause: PauseFor::Minutes(30)
        })
    );
}

#[test]
fn resume_ends_snooze() {
    let mut rt = ready();
    pause_thirty(&mut rt);
    let tile = format!("workspace-tile-{}", rt.state.view_state().team_id);
    rt.click(&tile);
    assert!(
        !has_key(&rt, "workspace-menu-pause"),
        "paused: Resume shows"
    );
    rt.click("workspace-menu-resume");
    assert_eq!(count(&rt, |c| *c == Command::EndSnooze), 1);
    wait(&mut rt, "the resume", |s| !s.view_state().dnd_badge);
}

#[test]
fn badge_shows_while_paused() {
    let mut rt = ready();
    assert!(!has_key(&rt, "rail-paused"));
    pause_thirty(&mut rt);
    assert!(has_key(&rt, "rail-paused"));
    let tile = format!("workspace-tile-{}", rt.state.view_state().team_id);
    rt.click(&tile);
    rt.click("workspace-menu-resume");
    wait(&mut rt, "the resume", |s| !s.view_state().dnd_badge);
    assert!(!has_key(&rt, "rail-paused"));
}

#[test]
fn custom_opens_date_modal() {
    let mut rt = ready();
    open_pause(&mut rt);
    let custom = rt
        .state
        .view_state()
        .dnd_menu
        .options
        .iter()
        .position(|o| o.kind.is_none())
        .expect("a Custom row");
    rt.click(&format!("pause-{custom}"));
    assert!(has_key(&rt, "schedule-close"), "the date and time modal");
    assert!(has_text(&rt, "Pause notifications"));
    // Its default is in the future: Pause sends the snooze.
    rt.click("schedule-save");
    assert_eq!(count(&rt, |c| matches!(c, Command::Snooze { .. })), 1);
}

#[test]
fn edit_default_preferences_opens_notifications() {
    let mut rt = ready();
    open_bell(&mut rt);
    rt.click("bell-more");
    rt.click("bell-edit-prefs");
    assert!(
        has_key(&rt, "prefs-notifications"),
        "opens at Notifications"
    );
}

#[test]
fn set_a_schedule_opens_notifications() {
    let mut rt = ready();
    open_pause(&mut rt);
    rt.click("pause-schedule");
    settle(&mut rt);
    assert!(has_key(&rt, "prefs-notifications"));
    // Scrolled so the whole schedule shows (below the fold otherwise).
    let modal = info(&rt, "prefs").expect("prefs").rect;
    let schedule = info(&rt, "notif-schedule").expect("schedule").rect;
    assert!(
        schedule[1] + schedule[3] <= modal[1] + modal[3],
        "schedule {schedule:?} in a modal {modal:?}"
    );
}
