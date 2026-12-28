//! The send button's schedule menu, the custom date and time modal (also behind Remind me
//! Custom) and the composer clearing on schedule success. Headless, on the demo workspace.

use crate::support;
use rune::{Key, Mods, Runtime};
use rusty_slack::ui::State;
use slack_core::{Command, ComposerCleared, Doc, ScheduledCommand, composer_key};
use std::sync::Arc;
use support::{channel, count, demo_runtime_keys, has_key, info, press, settle, type_text};

fn with_text(text: &str) -> Runtime<State> {
    let mut rt = demo_runtime_keys();
    type_text(&mut rt, text);
    settle(&mut rt);
    rt.state.record_commands();
    rt
}

fn schedules(rt: &Runtime<State>) -> Vec<Command> {
    rt.state
        .sent_commands()
        .iter()
        .filter(|c| matches!(c, Command::Scheduled(ScheduledCommand::ScheduleDoc { .. })))
        .cloned()
        .collect()
}

fn unix_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64
}

/// Opens the custom time modal from the send menu.
fn open_custom(rt: &mut Runtime<State>) {
    rt.click("composer-send-options");
    settle(rt);
    rt.click("schedule-custom");
    settle(rt);
    assert!(has_key(rt, "schedule-modal"));
}

/// "Other date…" ends the long date menu, which scrolls when the window has no room for it:
/// Up from nothing wraps to it, and the menu scrolls it into view.
fn pick_other_date(rt: &mut Runtime<State>) {
    press(rt, Key::Up, Mods::NONE);
    settle(rt);
    press(rt, Key::Enter, Mods::NONE);
}

/// Replaces the date field's text.
fn type_date(rt: &mut Runtime<State>, date: &str) {
    if !has_key(rt, "schedule-date") {
        rt.click("schedule-date-select");
        settle(rt);
        pick_other_date(rt);
        settle(rt);
    }
    rt.click("schedule-date");
    press(rt, Key::Command('a'), Mods::CMD);
    type_text(rt, date);
    settle(rt);
}

#[test]
#[ignore = "scheduling is off (#70)"]
fn send_chevron_opens_schedule_menu() {
    let mut rt = with_text("see you then");
    rt.click("composer-send-options");
    settle(&mut rt);
    assert!(has_key(&rt, "schedule-menu"));
    assert!(has_key(&rt, "schedule-option-0"));
    assert!(has_key(&rt, "schedule-custom"));
    // Slack's menu is 260 wide.
    let w = info(&rt, "schedule-menu").unwrap().rect[2];
    assert!((w - 260.0).abs() < 1.0, "menu width {w}");
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);
    assert!(!has_key(&rt, "schedule-menu"));
}

#[test]
fn send_chevron_inside_send_tile() {
    let rt = with_text("see you then");
    let tile = info(&rt, "composer-send-tile").expect("tile").rect;
    let chevron = info(&rt, "composer-send-options").expect("chevron").rect;
    let send = info(&rt, "composer-send").expect("send").rect;
    for r in [chevron, send] {
        assert!(
            r[0] >= tile[0] - 0.5
                && r[1] >= tile[1] - 0.5
                && r[0] + r[2] <= tile[0] + tile[2] + 0.5
                && r[1] + r[3] <= tile[1] + tile[3] + 0.5,
            "{r:?} not inside {tile:?}"
        );
    }
}

#[test]
#[ignore = "scheduling is off (#70)"]
fn date_field_selects_a_day_or_types() {
    let mut rt = with_text("see you then");
    open_custom(&mut rt);
    // A select, not a text box, until "Other date…".
    assert!(!has_key(&rt, "schedule-date"));
    rt.click("schedule-date-select");
    settle(&mut rt);
    assert!(has_key(&rt, "schedule-date-menu-13"));
    assert!(!has_key(&rt, "schedule-date-menu-14"));
    // Tomorrow, not today: today at the chosen time may have passed, which adds an
    // error row and pushes the menu below the test window.
    rt.click("schedule-date-menu-1");
    settle(&mut rt);
    // The field still takes the pick.
    assert!(!has_key(&rt, "schedule-date"));
    rt.click("schedule-date-select");
    settle(&mut rt);
    pick_other_date(&mut rt);
    settle(&mut rt);
    assert!(has_key(&rt, "schedule-date"));
}

#[test]
fn send_chevron_disabled_without_text() {
    let mut rt = demo_runtime_keys();
    rt.click("composer-send-options");
    settle(&mut rt);
    assert!(!has_key(&rt, "schedule-menu"));
}

#[test]
#[ignore = "scheduling is off (#70)"]
fn schedule_row_sends_schedule() {
    let mut rt = with_text("see you then");
    rt.click("composer-send-options");
    settle(&mut rt);
    rt.click("schedule-option-0");
    let sent = schedules(&rt);
    let [
        Command::Scheduled(ScheduledCommand::ScheduleDoc {
            conversation: c,
            thread: None,
            doc,
            post_at,
        }),
    ] = sent.as_slice()
    else {
        panic!("one ScheduleDoc, got {sent:?}");
    };
    assert_eq!(c, &channel(&rt));
    assert_eq!(doc, &Doc::from_mrkdwn("see you then"));
    assert!(*post_at > unix_now());
    // Core clears the composer on success, not the app.
    assert_eq!(rt.state.composer_text(), "see you then");
}

#[test]
#[ignore = "scheduling is off (#70)"]
fn custom_time_modal_disables_out_of_range() {
    let mut rt = with_text("later");
    open_custom(&mut rt);
    // The default (tomorrow 9:00) is valid.
    assert!(!has_key(&rt, "schedule-error"));
    type_date(&mut rt, "2020-01-01");
    assert!(has_key(&rt, "schedule-error"));
    rt.click("schedule-save");
    assert!(schedules(&rt).is_empty());
    // Junk is not a date either.
    type_date(&mut rt, "never");
    assert!(has_key(&rt, "schedule-error"));
    // Too far ahead.
    type_date(&mut rt, "2099-01-01");
    assert!(has_key(&rt, "schedule-error"));
    rt.click("schedule-save");
    assert!(schedules(&rt).is_empty());
    // Back in range: the error goes.
    type_date(&mut rt, "tomorrow");
    assert!(!has_key(&rt, "schedule-error"));
}

#[test]
#[ignore = "scheduling is off (#70)"]
fn custom_time_modal_schedules() {
    let mut rt = with_text("see you then");
    open_custom(&mut rt);
    assert!(info(&rt, "schedule-modal").unwrap().rect[2] >= 519.0);
    type_date(&mut rt, "tomorrow");
    // 0:45 is quarter 3 (0:00 is 0); the menu opens at the chosen time, further down.
    rt.click("schedule-time");
    settle(&mut rt);
    rt.update(|_, tx| tx.scroll_into_view("schedule-time-menu-3".to_string()));
    rt.frame(0.05);
    settle(&mut rt);
    rt.click("schedule-time-menu-3");
    settle(&mut rt);
    rt.click("schedule-save");
    let sent = schedules(&rt);
    let [
        Command::Scheduled(ScheduledCommand::ScheduleDoc {
            conversation: c,
            thread: None,
            doc,
            post_at,
        }),
    ] = sent.as_slice()
    else {
        panic!("one ScheduleDoc, got {sent:?}");
    };
    assert_eq!(c, &channel(&rt));
    assert_eq!(doc, &Doc::from_mrkdwn("see you then"));
    // The demo runs in UTC: tomorrow at 0:45 is between 45 minutes and 25 hours out.
    let ahead = post_at - unix_now();
    assert!(
        (45 * 60..25 * 3600 + 60).contains(&ahead) && post_at % 86_400 == 45 * 60,
        "{post_at}"
    );
    settle(&mut rt);
    assert!(!has_key(&rt, "schedule-modal"));
}

#[test]
fn remind_custom_opens_modal_and_sets_due() {
    let mut rt = demo_runtime_keys();
    press(&mut rt, Key::Up, Mods::SHIFT);
    let ts = rt.state.focused_message().expect("focused").to_string();
    rt.state.record_commands();
    press(&mut rt, Key::Text("m".into()), Mods::NONE);
    settle(&mut rt);
    rt.click("remind-custom");
    settle(&mut rt);
    assert!(has_key(&rt, "schedule-modal"));
    type_date(&mut rt, "tomorrow");
    rt.click("schedule-save");
    let sent: Vec<Command> = rt.state.sent_commands().to_vec();
    let [
        Command::SetDue {
            channel: c,
            ts: t,
            due: Some(due),
        },
    ] = sent.as_slice()
    else {
        panic!("one SetDue with a time, got {sent:?}");
    };
    assert_eq!((c, t), (&channel(&rt), &ts));
    assert!(*due > unix_now());
    assert_eq!(
        count(&rt, |c| matches!(
            c,
            Command::Scheduled(ScheduledCommand::ScheduleDoc { .. })
        )),
        0
    );
    settle(&mut rt);
    assert!(!has_key(&rt, "schedule-modal"));
}

#[test]
fn composer_clears_on_signal() {
    let mut rt = with_text("scheduled text");
    let key = composer_key(&channel(&rt), None);
    let signal = |text: &str, seq| ComposerCleared {
        key: key.clone(),
        text: text.into(),
        doc: None,
        seq,
    };
    let publish = |rt: &mut Runtime<State>, c: ComposerCleared| {
        let mut v = rt.state.view_state().clone();
        v.composer_cleared = Some(c);
        rt.state.publish_view(Arc::new(v));
        rt.invalidate();
        settle(rt);
    };
    // Text that changed since is kept.
    publish(&mut rt, signal("something else", 1));
    assert_eq!(rt.state.composer_text(), "scheduled text");
    // The same text clears once; the same seq again leaves later typing alone.
    publish(&mut rt, signal("scheduled text", 2));
    assert_eq!(rt.state.composer_text(), "");
    type_text(&mut rt, "scheduled text");
    publish(&mut rt, signal("scheduled text", 2));
    assert_eq!(rt.state.composer_text(), "scheduled text");
}
