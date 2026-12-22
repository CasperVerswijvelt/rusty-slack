//! The day chip's "Jump to" menu: it opens from the chip (inline or stuck), its entries send
//! `JumpToDate`, the jump lands the day's chip at the top of the list, the chip in the thread
//! pane stays a label, and an app left open overnight turns "Today" into "Yesterday".
//! Headless, on demo data.

mod support;
use chrono::DateTime;
use rune::{Key, Mods, Runtime};
use rusty_slack::ui::{self, State};
use slack_core::{Command, JumpTarget};
use std::time::Duration;
use support::{demo_runtime_keys, has_key, has_text, info, press, settle, step, wait};

const LIST: &str = "message-list";

fn opened() -> Runtime<State> {
    let mut rt = demo_runtime_keys();
    rt.poll = Some(ui::poll);
    rt.state.open_channel("CDEMOFIRE");
    wait(&mut rt, "messages", |s| {
        s.view_state().selected.as_deref() == Some("CDEMOFIRE")
            && s.view_state().messages.len() > 20
    });
    settle(&mut rt);
    rt
}

fn rect(rt: &Runtime<State>, key: &str) -> Option<[f32; 4]> {
    info(rt, key).map(|e| e.rect)
}

/// The jump buttons of the chips in the list's view, top first.
fn chips(rt: &Runtime<State>) -> Vec<(String, [f32; 4])> {
    let list = rect(rt, LIST).unwrap();
    let mut v: Vec<_> = rt
        .elements()
        .into_iter()
        .filter(|e| !e.exiting)
        .filter_map(|e| Some((e.key.clone()?, e.rect)))
        .filter(|(k, r)| {
            k.starts_with("jump-day-") && r[1] >= list[1] && r[1] + r[3] <= list[1] + list[3]
        })
        .collect();
    v.sort_by(|a, b| a.1[1].total_cmp(&b.1[1]));
    v
}

fn jumps(rt: &Runtime<State>) -> Vec<JumpTarget> {
    rt.state
        .sent_commands()
        .iter()
        .filter_map(|c| match c {
            Command::JumpToDate { target, .. } => Some(*target),
            _ => None,
        })
        .collect()
}

/// A press and release at the middle of `r`, as a pointer does (a chip stuck under the header
/// is found by where it is drawn).
fn click_in(rt: &mut Runtime<State>, r: [f32; 4]) {
    let (x, y) = (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    rt.pointer_move(x, y);
    rt.frame(1.0 / 60.0);
    rt.pointer_down(x, y);
    rt.frame(1.0 / 60.0);
    rt.pointer_up(x, y);
    rt.frame(1.0 / 60.0);
}

fn scroll_to(rt: &mut Runtime<State>, y: f32) {
    rt.update(|_, tx| tx.scroll_to_y(LIST, y));
    step(rt, 1.0 / 60.0);
    step(rt, 1.0 / 60.0);
}

#[test]
fn the_chip_opens_the_jump_menu_and_each_entry_sends_its_target() {
    let entries = [
        ("day-jump-today", JumpTarget::Today),
        ("day-jump-yesterday", JumpTarget::Yesterday),
        ("day-jump-last-week", JumpTarget::LastWeek),
        ("day-jump-last-month", JumpTarget::LastMonth),
        ("day-jump-beginning", JumpTarget::Beginning),
    ];
    for (key, target) in entries {
        let mut rt = opened();
        let (chip, _) = chips(&rt).remove(0);
        rt.click(&chip);
        settle(&mut rt);
        assert!(has_key(&rt, "day-menu"), "the menu opens");
        assert!(has_text(&rt, "Jump to..."));
        for (k, _) in entries {
            assert!(has_key(&rt, k), "{k}");
        }
        rt.click(key);
        assert_eq!(jumps(&rt), [target], "{key}");
        assert!(!rt.state.menu_open());
    }
}

#[test]
fn the_menu_sits_left_aligned_under_its_chip() {
    let mut rt = opened();
    scroll_to(&mut rt, 1500.0);
    let (_, chip_rect) = chips(&rt).remove(0);
    click_in(&mut rt, chip_rect);
    settle(&mut rt);
    let menu = rect(&rt, "day-menu").expect("the menu");
    assert!(
        (menu[0] - chip_rect[0]).abs() < 1.0,
        "{menu:?} {chip_rect:?}"
    );
    assert!(
        menu[1] >= chip_rect[1] + chip_rect[3],
        "{menu:?} {chip_rect:?}"
    );
}

#[test]
fn keys_move_through_the_menu_and_escape_closes_it() {
    let mut rt = opened();
    let (chip, _) = chips(&rt).remove(0);
    rt.click(&chip);
    settle(&mut rt);
    press(&mut rt, Key::Down, Mods::NONE);
    press(&mut rt, Key::Down, Mods::NONE);
    press(&mut rt, Key::Enter, Mods::NONE);
    assert_eq!(jumps(&rt), [JumpTarget::Yesterday]);

    let mut rt = opened();
    let (chip, _) = chips(&rt).remove(0);
    rt.click(&chip);
    settle(&mut rt);
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);
    assert!(!has_key(&rt, "day-menu"));
    assert!(jumps(&rt).is_empty());
}

#[test]
fn the_chip_is_a_button_with_a_name_and_a_stuck_chip_works_too() {
    let mut rt = opened();
    scroll_to(&mut rt, 2000.0);
    let list = rect(&rt, LIST).unwrap();
    // The chip stuck under the header.
    let (chip, r) = chips(&rt)
        .into_iter()
        .find(|(_, r)| r[1] <= list[1] + 8.0 && r[1] + r[3] > list[1])
        .expect("a stuck chip");
    let e = info(&rt, &chip).unwrap();
    assert_eq!(e.role, "button");
    assert!(
        e.label.as_deref().is_some_and(|l| l.contains("jump")),
        "{:?}",
        e.label
    );
    click_in(&mut rt, r);
    settle(&mut rt);
    assert!(has_key(&rt, "day-menu"), "{r:?}");
}

#[test]
fn the_room_beside_a_stuck_chip_still_reaches_the_messages() {
    let mut rt = opened();
    scroll_to(&mut rt, 2000.0);
    let list = rect(&rt, LIST).unwrap();
    let (_, r) = chips(&rt)
        .into_iter()
        .find(|(_, r)| r[1] <= list[1] + 8.0 && r[1] + r[3] > list[1])
        .expect("a stuck chip");
    let before = rt
        .elements()
        .into_iter()
        .filter(|e| e.key.as_deref().is_some_and(|k| k.starts_with("actions-")))
        .count();
    // Left of the chip, on the message under the row.
    rt.pointer_move(list[0] + 60.0, r[1] + r[3] / 2.0);
    rt.frame(1.0 / 60.0);
    rt.frame(1.0 / 60.0);
    let after = rt
        .elements()
        .into_iter()
        .filter(|e| e.key.as_deref().is_some_and(|k| k.starts_with("actions-")))
        .count();
    assert!(after > before, "the message under the row takes the hover");
}

#[test]
fn midnight_turns_today_into_yesterday_without_input() {
    let mut rt = opened();
    // The demo's newest message is in the past: make its day today on the wall clock.
    let last: i64 = rt
        .state
        .view_state()
        .messages
        .last()
        .and_then(|m| m.ts.split('.').next()?.parse().ok())
        .unwrap();
    let day = slack_core::day_in(
        DateTime::from_timestamp(last, 0).unwrap(),
        chrono_tz::Tz::UTC,
    );
    let noon = day.and_hms_opt(12, 0, 0).unwrap().and_utc();
    rt.set_wall_time(noon.into());
    rt.update(|s, tx| {
        ui::poll(s, 0.0, tx);
    });
    settle(&mut rt);
    assert!(has_text(&rt, "Today"), "the newest day is today");
    assert!(!has_text(&rt, "Yesterday"));
    // The clock runs on past midnight; nothing else happens, no input and no polling.
    rt.advance_wall_time(Duration::from_secs(13 * 3600));
    step(&mut rt, 1.0 / 60.0);
    step(&mut rt, 1.0 / 60.0);
    assert!(!has_text(&rt, "Today"), "Today stays after the day changed");
    assert!(has_text(&rt, "Yesterday"));
}

/// Jumps from the first visible chip with menu entry `entry`; returns the row core scrolled to.
fn jump_with(rt: &mut Runtime<State>, entry: &str) -> Option<String> {
    // The last chip is an inline one, never the stuck row.
    let (_, r) = chips(rt).pop().unwrap();
    click_in(rt, r);
    settle(rt);
    let item = rect(rt, entry).unwrap_or_else(|| panic!("{entry} not drawn"));
    click_in(rt, item);
    // As the host does when core publishes: the wake-up takes the view and does its scroll.
    let deadline = std::time::Instant::now() + Duration::from_secs(20);
    while rt.state.view_state().day_scroll.is_none() {
        assert!(std::time::Instant::now() < deadline, "no day scroll");
        std::thread::sleep(Duration::from_millis(10));
        rt.update(|s, tx| s.wake_refresh(tx, false));
    }
    rt.invalidate();
    settle(rt);
    rt.state
        .view_state()
        .day_scroll
        .as_ref()
        .unwrap()
        .to
        .clone()
}

#[test]
fn a_jump_puts_the_chip_at_the_top_with_its_first_message_under_it() {
    for entry in ["day-jump-beginning", "day-jump-last-month"] {
        let mut rt = opened();
        // The demo's newest message is in the past: let its day be today.
        let last: i64 = rt
            .state
            .view_state()
            .messages
            .last()
            .and_then(|m| m.ts.split('.').next()?.parse().ok())
            .unwrap();
        rt.set_wall_time(DateTime::from_timestamp(last, 0).unwrap().into());
        let to = jump_with(&mut rt, entry).expect("a message");
        let list = rect(&rt, LIST).unwrap();
        let chip = rect(&rt, &format!("jump-day-{to}")).expect("the day's chip");
        let message = rect(&rt, &to).expect("its first message");
        assert!(
            chip[1] - list[1] < 10.0 && chip[1] >= list[1],
            "{entry}: chip at the top: {chip:?} in {list:?}"
        );
        assert!(
            message[1] >= chip[1] + chip[3] - 1.0 && message[1] < chip[1] + chip[3] + 8.0,
            "{entry}: message right under: {message:?} {chip:?}"
        );
        // The chip that landed is a button still.
        click_in(&mut rt, chip);
        settle(&mut rt);
        assert!(
            has_key(&rt, "day-menu"),
            "{entry}: the landed chip opens the menu"
        );
    }
}

#[test]
fn a_jump_to_the_bottom_ends_at_the_latest_message() {
    let mut rt = opened();
    scroll_to(&mut rt, 1500.0);
    // Today (the wall clock) is long after the demo's newest message: nothing on or after it.
    let to = jump_with(&mut rt, "day-jump-today");
    assert_eq!(to, None);
    let last = rt.state.view_state().messages.last().unwrap().ts.clone();
    let list = rect(&rt, LIST).unwrap();
    let r = rect(&rt, &last).expect("the newest message is drawn");
    assert!(r[1] + r[3] <= list[1] + list[3] + 1.0, "{r:?} {list:?}");
}

/// Opens the calendar from the newest day's chip, with the wall clock on that day: returns the day.
fn calendar_opened() -> (Runtime<State>, chrono::NaiveDate) {
    let mut rt = opened();
    let last: i64 = rt
        .state
        .view_state()
        .messages
        .last()
        .and_then(|m| m.ts.split('.').next()?.parse().ok())
        .unwrap();
    let now = DateTime::from_timestamp(last, 0).unwrap();
    rt.set_wall_time(now.into());
    rt.update(|s, tx| {
        ui::poll(s, 0.0, tx);
    });
    settle(&mut rt);
    let (_, r) = chips(&rt).pop().unwrap();
    click_in(&mut rt, r);
    settle(&mut rt);
    let item = rect(&rt, "day-jump-date").expect("the specific date entry");
    click_in(&mut rt, item);
    settle(&mut rt);
    assert!(has_key(&rt, "day-calendar"), "the calendar opens");
    assert!(!has_key(&rt, "day-menu"), "the menu closed");
    (rt, slack_core::day_in(now, chrono_tz::Tz::UTC))
}

fn cell(day: chrono::NaiveDate) -> String {
    format!("day-calendar-day-{}", day.format("%Y-%m-%d"))
}

#[test]
fn the_calendar_opens_on_the_chips_day_and_a_click_jumps_to_that_day() {
    let (mut rt, day) = calendar_opened();
    assert!(has_key(&rt, &cell(day)), "the chip's month is shown");
    let before = day.pred_opt().unwrap();
    let r = rect(&rt, &cell(before)).expect("the day before");
    click_in(&mut rt, r);
    assert_eq!(jumps(&rt), [JumpTarget::Day(before)]);
    settle(&mut rt);
    assert!(!has_key(&rt, "day-calendar"));
}

#[test]
fn keys_pick_a_day_and_the_future_stays_out_of_reach() {
    // Today is the newest day: the arrow cannot go on into the future, so Enter takes today.
    let (mut rt, day) = calendar_opened();
    press(&mut rt, Key::Right, Mods::NONE);
    press(&mut rt, Key::Enter, Mods::NONE);
    assert_eq!(jumps(&rt), [JumpTarget::Day(day)]);

    let (mut rt, day) = calendar_opened();
    press(&mut rt, Key::Left, Mods::NONE);
    press(&mut rt, Key::Enter, Mods::NONE);
    assert_eq!(jumps(&rt), [JumpTarget::Day(day.pred_opt().unwrap())]);
}

#[test]
fn escape_closes_the_calendar_without_a_jump() {
    let (mut rt, _) = calendar_opened();
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);
    assert!(!has_key(&rt, "day-calendar"));
    assert!(jumps(&rt).is_empty());
}

#[test]
fn a_conversation_change_closes_the_calendar_and_the_sidebar_still_works() {
    let (mut rt, _) = calendar_opened();
    assert!(rt.state.overlay_open(), "the open calendar is an overlay");
    // A notification click opens another channel under the calendar.
    rt.state.notification_clicked("CDEMOGEN", None);
    wait(&mut rt, "the other channel", |s| {
        s.view_state().selected.as_deref() == Some("CDEMOGEN")
    });
    assert!(!has_key(&rt, "day-calendar"), "the calendar closed");
    assert!(!rt.state.overlay_open());
    rt.click("CDEMOANN");
    wait(&mut rt, "the first sidebar click", |s| {
        s.view_state().selected.as_deref() == Some("CDEMOANN")
    });
}

#[test]
fn a_day_scroll_waiting_for_its_page_is_dropped_when_the_channel_changes() {
    let mut rt = opened();
    let mut view = rt.state.view_state().clone();
    view.day_scroll = Some(slack_core::DayScroll { seq: 9, to: None });
    rt.state.publish_view(std::sync::Arc::new(view));
    assert!(rt.state.day_scroll_pending());
    rt.state.notification_clicked("CDEMOGEN", None);
    wait(&mut rt, "the other channel", |s| {
        s.view_state().selected.as_deref() == Some("CDEMOGEN")
    });
    assert!(
        !rt.state.day_scroll_pending(),
        "it would scroll the new list"
    );
}

/// The stuck chip's pill in the list: its key and rect.
fn stuck_pill(rt: &Runtime<State>) -> Option<(String, [f32; 4])> {
    let top = rect(rt, LIST)?[1];
    chips(rt)
        .into_iter()
        .find(|(_, r)| r[1] <= top + 8.0 && r[1] + r[3] > top)
}

/// The pointer comes onto the stuck chip through the message under it (which builds its
/// toolbar and hover), at many scroll offsets and two window sizes. Where the toolbar does not
/// cover the chip the chip takes the click; where it does, a toolbar button takes it (the only
/// thing above the chip), never the message row.
#[test]
fn the_stuck_chip_is_reached_through_the_message_under_it() {
    for size in [ui::theme::MIN_WINDOW, (1200.0, 800.0)] {
        let state = support::demo_state();
        state.open_channel("CDEMOFIRE");
        let mut rt = Runtime::new(state, ui::view, size, rune::Env::new(true, 1.0));
        rt.frame(0.0);
        rt.frame(1.0 / 60.0);
        wait(&mut rt, "messages", |s| {
            s.view_state().selected.as_deref() == Some("CDEMOFIRE")
                && s.view_state().messages.len() > 20
        });
        settle(&mut rt);
        let (mut tried, mut chip_clicks, mut bar_clicks) = (0, 0, 0);
        for i in 0..16 {
            scroll_to(&mut rt, 400.0 + i as f32 * 131.0);
            let Some((_, pill)) = stuck_pill(&rt) else {
                continue;
            };
            let mid = pill[1] + pill[3] / 2.0;
            // On the message just under the chip, long enough for its toolbar to build.
            rt.pointer_move(pill[0] + pill[2] / 2.0, pill[1] + pill[3] + 6.0);
            settle(&mut rt);
            // The toolbar buttons that meet the chip's middle line, with where they overlap it.
            let bars: Vec<[f32; 4]> = rt
                .elements()
                .into_iter()
                .filter(|e| e.key.as_deref().is_some_and(|k| k.starts_with("actions-")))
                .map(|e| e.rect)
                .collect();
            let covered: Vec<f32> = rt
                .elements()
                .into_iter()
                .filter(|e| e.role == "button" && !e.exiting)
                .filter(|e| {
                    bars.iter().any(|b| {
                        e.rect[0] >= b[0]
                            && e.rect[0] + e.rect[2] <= b[0] + b[2]
                            && e.rect[1] >= b[1]
                            && e.rect[1] + e.rect[3] <= b[1] + b[3]
                    })
                })
                .filter(|e| e.rect[1] <= mid && mid <= e.rect[1] + e.rect[3])
                .filter(|e| e.rect[0] + e.rect[2] > pill[0] && e.rect[0] < pill[0] + pill[2])
                .map(|e| {
                    e.rect[0].max(pill[0]) / 2.0
                        + (e.rect[0] + e.rect[2]).min(pill[0] + pill[2]) / 2.0
                })
                .collect();
            let x = covered.first().copied().unwrap_or(pill[0] + 6.0);
            let commands = rt.state.sent_commands().len();
            // Up onto the point in steps, a frame each.
            let mut y = pill[1] + pill[3] + 6.0;
            while y > mid {
                y = (y - 3.0).max(mid);
                rt.pointer_move(x, y);
                rt.frame(1.0 / 60.0);
            }
            rt.pointer_down(x, mid);
            rt.frame(1.0 / 60.0);
            rt.pointer_up(x, mid);
            settle(&mut rt);
            tried += 1;
            if covered.is_empty() {
                assert!(
                    has_key(&rt, "day-menu"),
                    "{size:?} offset {i}: the chip took no click"
                );
                chip_clicks += 1;
            } else {
                assert!(
                    !has_key(&rt, "day-menu"),
                    "{size:?} offset {i}: the chip took the toolbar's click"
                );
                assert!(
                    rt.state.sent_commands().len() > commands || rt.state.overlay_open(),
                    "{size:?} offset {i}: no toolbar button took the click"
                );
                bar_clicks += 1;
            }
            press(&mut rt, Key::Escape, Mods::NONE);
            settle(&mut rt);
        }
        println!(
            "{size:?}: {tried} offsets, {chip_clicks} on the chip, {bar_clicks} on the toolbar"
        );
        assert!(
            tried >= 8,
            "{size:?}: only {tried} offsets had a stuck chip"
        );
    }
}
