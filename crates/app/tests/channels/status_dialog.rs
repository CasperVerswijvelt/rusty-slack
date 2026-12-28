//! The set-status dialog's chosen end, pause, recents and layers. Headless, on demo data.

use crate::support;
use chrono::NaiveDate;
use rune::{Env, Key, Mods, Runtime};
use rusty_slack::ui::{self, State};
use slack_core::{Availability, ClearAfter, Command, FormKey};
use support::{demo_state, has_key, info, press, settle, step, type_text, wait, wait_synced};

const SHIFT_CMD: Mods = Mods {
    shift: true,
    ..Mods::CMD
};

fn open_at(size: (f32, f32)) -> Runtime<State> {
    let mut rt = Runtime::new(demo_state(), ui::view, size, Env::new(true, 1.0));
    rt.on_key = Some(ui::on_key);
    rt.frame(0.0);
    rt.frame(1.0 / 60.0);
    wait_synced(&mut rt);
    open(&mut rt);
    rt
}

fn open(rt: &mut Runtime<State>) {
    press(rt, Key::Command('y'), SHIFT_CMD);
    settle(rt);
    assert!(has_key(rt, "status-modal"));
}

fn click(rt: &mut Runtime<State>, key: &str) {
    rt.click(key);
    settle(rt);
}

fn key(rt: &mut Runtime<State>, key: Key) {
    press(rt, key, Mods::NONE);
    settle(rt);
}

/// What the last save sent: its end and its pause.
fn saved(rt: &Runtime<State>) -> Option<(ClearAfter, bool)> {
    rt.state.sent_commands().iter().rev().find_map(|c| match c {
        Command::Availability(Availability::SetStatus { clear, pause, .. }) => {
            Some((*clear, *pause))
        }
        _ => None,
    })
}

/// Scrolls `key` into view, then clicks it.
fn reveal_click(rt: &mut Runtime<State>, key: &str) {
    rt.update(|_, tx| tx.scroll_into_view(key.to_string()));
    step(rt, 0.05);
    settle(rt);
    click(rt, key);
}

fn pick_custom(rt: &mut Runtime<State>) {
    click(rt, "status-clear-after");
    click(rt, "status-clear-menu-custom");
}

/// The dialog's default date, in your zone.
fn default_date(rt: &Runtime<State>) -> NaiveDate {
    let (date, _) = rt.state.view_state().status_dialog.custom_default();
    NaiveDate::parse_from_str(&date, "%Y-%m-%d").unwrap()
}

#[test]
fn a_chosen_date_and_time_is_saved_with_the_pause() {
    let mut rt = open_at((1200.0, 800.0));
    type_text(&mut rt, "Away");
    settle(&mut rt);
    let start = default_date(&rt);
    pick_custom(&mut rt);
    click(&mut rt, "status-date");
    assert!(has_key(&rt, "status-calendar-surface"));
    // The calendar starts on the chosen day: one to the right is the next.
    key(&mut rt, Key::Right);
    key(&mut rt, Key::Enter);
    assert!(!has_key(&rt, "status-calendar-surface"));
    click(&mut rt, "status-time");
    reveal_click(&mut rt, "status-time-menu-40");
    click(&mut rt, "status-pause");
    click(&mut rt, "status-save");
    let next = start.succ_opt().unwrap().format("%Y-%m-%d").to_string();
    let end = rt
        .state
        .view_state()
        .status_dialog
        .custom_end(&next, (10, 0))
        .unwrap();
    assert_eq!(saved(&rt), Some((end, true)));
}

#[test]
fn a_past_end_disables_save() {
    let mut rt = open_at((1200.0, 800.0));
    type_text(&mut rt, "Away");
    settle(&mut rt);
    let today = rt.state.view_state().status_dialog.today();
    pick_custom(&mut rt);
    assert!(!has_key(&rt, "status-error"));
    if default_date(&rt) != today {
        click(&mut rt, "status-date");
        key(&mut rt, Key::Left);
        key(&mut rt, Key::Enter);
    }
    // Today at 0:00 has passed.
    click(&mut rt, "status-time");
    reveal_click(&mut rt, "status-time-menu-0");
    assert!(has_key(&rt, "status-error"));
    click(&mut rt, "status-save");
    press(&mut rt, Key::Enter, Mods::NONE);
    assert_eq!(saved(&rt), None);
    assert!(has_key(&rt, "status-modal"));
}

/// The end the status has passes while the dialog is open: the typed text stays.
#[test]
fn a_kept_end_that_passed_disables_save() {
    let mut rt = open_at((1200.0, 800.0));
    click(&mut rt, "status-preset-0");
    click(&mut rt, "status-save");
    let first = saved(&rt);
    assert!(first.is_some());
    wait(&mut rt, "the status", |s| {
        s.view_state()
            .self_status
            .as_ref()
            .is_some_and(|st| st.text == "In a meeting")
    });
    open(&mut rt);
    type_text(&mut rt, " again");
    settle(&mut rt);
    assert!(!has_key(&rt, "status-error"));
    slack_core::status::advance_test_clock(3601);
    rt.update(|_, _| {});
    settle(&mut rt);
    assert!(has_key(&rt, "status-error"));
    click(&mut rt, "status-save");
    press(&mut rt, Key::Enter, Mods::NONE);
    assert_eq!(saved(&rt), first);
    let (text, ..) = rt.state.status_modal_fields().unwrap();
    assert_eq!(text, "In a meeting again");
}

#[test]
fn pause_needs_an_end() {
    let mut rt = open_at((1200.0, 800.0));
    type_text(&mut rt, "Away");
    settle(&mut rt);
    click(&mut rt, "status-pause");
    assert!(has_key(&rt, "status-pause-hint"));
    click(&mut rt, "status-save");
    assert_eq!(saved(&rt), Some((ClearAfter::Never, false)));
    open(&mut rt);
    // The presets show without a text.
    press(&mut rt, Key::Command('a'), Mods::CMD);
    press(&mut rt, Key::Backspace, Mods::NONE);
    settle(&mut rt);
    click(&mut rt, "status-preset-0");
    click(&mut rt, "status-pause");
    click(&mut rt, "status-save");
    assert_eq!(saved(&rt), Some((ClearAfter::Hour1, true)));
}

#[test]
fn a_status_with_its_own_pause_opens_ticked() {
    let mut rt = open_at((1200.0, 800.0));
    click(&mut rt, "status-preset-0");
    click(&mut rt, "status-pause");
    click(&mut rt, "status-save");
    wait(&mut rt, "the pause", |s| {
        s.view_state().status_dialog.paused_by_status
    });
    open(&mut rt);
    click(&mut rt, "status-save");
    assert!(saved(&rt).is_some_and(|(_, pause)| pause));
}

#[test]
fn a_recent_row_fills_the_fields() {
    let mut rt = open_at((1200.0, 800.0));
    click(&mut rt, "status-recent-0");
    let (text, emoji, clear) = rt.state.status_modal_fields().unwrap();
    assert_eq!(text, "Focus time");
    assert_eq!(emoji.as_deref(), Some("headphones"));
    assert_eq!(clear, ClearAfter::Hour1);
}

#[test]
fn escape_closes_the_menu_or_calendar_first() {
    let mut rt = open_at((1200.0, 800.0));
    click(&mut rt, "status-clear-after");
    key(&mut rt, Key::Escape);
    assert!(!has_key(&rt, "status-clear-menu-custom"));
    assert!(has_key(&rt, "status-modal"));
    pick_custom(&mut rt);
    click(&mut rt, "status-date");
    key(&mut rt, Key::Escape);
    assert!(!has_key(&rt, "status-calendar-surface"));
    assert!(has_key(&rt, "status-modal"));
    key(&mut rt, Key::Escape);
    assert!(!has_key(&rt, "status-modal"));
}

/// The smallest window of `small_window.rs`: 732x540 at 150%.
#[test]
fn a_low_window_keeps_save_and_the_calendar_inside() {
    let (w, h) = (488.0, 360.0);
    let mut rt = open_at((w, h));
    let whole = |rt: &Runtime<State>, k: &str| {
        let e = info(rt, k).unwrap_or_else(|| panic!("{k} not shown"));
        let ([x, y, ew, eh], v) = (e.rect, e.visible);
        assert!(
            x >= 0.0 && y >= 0.0 && x + ew <= w + 0.5 && y + eh <= h + 0.5,
            "{k} {:?} leaves the window",
            e.rect
        );
        assert!(v[3] >= eh - 0.5, "{k} is clipped: {v:?} of {:?}", e.rect);
    };
    whole(&rt, "status-save");
    whole(&rt, "status-close");
    reveal_click(&mut rt, "status-clear-after");
    click(&mut rt, "status-clear-menu-custom");
    whole(&rt, "status-save");
    rt.update(|_, tx| tx.scroll_into_view("status-date".to_string()));
    step(&mut rt, 0.05);
    settle(&mut rt);
    whole(&rt, "status-date");
    click(&mut rt, "status-date");
    whole(&rt, "status-calendar-surface");
    // Every week of it, not only its frame.
    let days: Vec<String> = rt
        .elements()
        .into_iter()
        .filter_map(|e| e.key.filter(|k| k.starts_with("status-calendar-day-")))
        .collect();
    assert!(days.len() >= 28, "{} days", days.len());
    for day in days {
        whole(&rt, &day);
    }
}

#[test]
fn a_long_status_stays_on_one_line() {
    let mut rt = open_at((1200.0, 800.0));
    type_text(&mut rt, "Away");
    settle(&mut rt);
    let line = info(&rt, "status-input").expect("the field").rect[3];
    type_text(&mut rt, &" until the afternoon".repeat(4));
    settle(&mut rt);
    assert_eq!(info(&rt, "status-input").expect("the field").rect[3], line);
}

#[test]
fn a_refused_status_is_there_when_the_dialog_opens_again() {
    let mut rt = open_at((1200.0, 800.0));
    type_text(&mut rt, "demo-refused lunch");
    click(&mut rt, "status-save");
    wait(&mut rt, "the refusal", |s| {
        s.view_state().refused_form(&FormKey::Status).is_some()
    });
    assert!(!has_key(&rt, "status-modal"), "it never opens by itself");
    open(&mut rt);
    let sends = rt.state.sent_commands().len();
    click(&mut rt, "status-save");
    let again = rt.state.sent_commands()[sends..].iter().any(|c| {
        matches!(c, Command::Availability(Availability::SetStatus { text, .. })
            if text == "demo-refused lunch")
    });
    assert!(again);
}
