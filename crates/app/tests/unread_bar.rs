//! The bar over a channel with unread messages above the view: a click goes to the first
//! unread and "Mark as read" reads the channel. The bar leaves either way. Headless, on demo data.

mod support;
use rune::{Mods, PhysicalInput, Runtime};
use rusty_slack::ui::{State, theme};
use slack_core::Command;
use std::time::{Duration, Instant};
use support::{count, demo_runtime, has_key, info, settle, step, wait};

/// The demo channel with 300 unread messages: the first one is not loaded at open.
const CHANNEL: &str = "CDEMOFIRE";

fn opened(channel: &str) -> Runtime<State> {
    let mut rt = demo_runtime();
    rt.state.open_channel(channel);
    wait(&mut rt, "the bar", |s| {
        s.view_state().selected.as_deref() == Some(channel) && s.view_state().unread_bar.is_some()
    });
    settle(&mut rt);
    assert!(has_key(&rt, "unread-bar"));
    rt
}

fn click(rt: &mut Runtime<State>, key: &str) {
    let [x, y, w, h] = info(rt, key).expect("the control").rect;
    rt.pointer_move(x + w / 2.0, y + h / 2.0);
    rt.frame(1.0 / 60.0);
    rt.pointer_down(x + w / 2.0, y + h / 2.0);
    rt.frame(1.0 / 60.0);
    rt.pointer_up(x + w / 2.0, y + h / 2.0);
    step(rt, 1.0 / 60.0);
}

#[test]
fn a_click_on_the_bar_goes_to_the_first_unread() {
    let mut rt = opened(CHANNEL);
    let says = |t: &str| t.contains("new messages since");
    assert!(
        rt.elements()
            .iter()
            .any(|e| e.text.as_deref().is_some_and(says))
    );
    click(&mut rt, "unread-bar-jump");
    // As the host does when core publishes: the wake-up takes the view and does its scroll.
    // The list then reports the row it shows, which takes the bar.
    let deadline = Instant::now() + Duration::from_secs(20);
    while rt.state.view_state().unread_bar.is_some() {
        assert!(Instant::now() < deadline, "the bar stays");
        std::thread::sleep(Duration::from_millis(10));
        rt.update(|s, tx| s.wake_refresh(tx, false));
        step(&mut rt, 1.0 / 60.0);
    }
    settle(&mut rt);
    let first = rt
        .state
        .view_state()
        .messages
        .iter()
        .find(|m| m.new_divider)
        .map(|m| m.ts.clone())
        .unwrap();
    let list = info(&rt, "message-list").unwrap().rect;
    let row = info(&rt, &first).expect("the first unread is drawn").rect;
    assert!(
        row[1] >= list[1] && row[1] < list[1] + 80.0,
        "{row:?} in {list:?}"
    );
    assert!(!has_key(&rt, "unread-bar"));
}

#[test]
fn mark_as_read_reads_the_channel_and_takes_the_bar() {
    let mut rt = opened(CHANNEL);
    let list = info(&rt, "message-list").unwrap().rect;
    click(&mut rt, "unread-bar-mark");
    wait(&mut rt, "no bar", |s| s.view_state().unread_bar.is_none());
    settle(&mut rt);
    let read = |c: &Command| matches!(c, Command::MarkRead { channel } if channel == CHANNEL);
    assert_eq!(count(&rt, read), 1);
    assert!(!has_key(&rt, "unread-bar"));
    assert_eq!(info(&rt, "message-list").unwrap().rect, list);
}

/// Both parts of the bar lie inside the list, which is drawn.
fn assert_bar_fits(rt: &mut Runtime<State>, size: (f32, f32)) {
    rt.set_viewport(size, 1.0);
    settle(rt);
    let list = info(rt, "message-list").unwrap().rect;
    assert!(list[2] > 0.0, "no list at {size:?}");
    for key in ["unread-bar-jump", "unread-bar-mark"] {
        let part = info(rt, key).expect(key).rect;
        assert!(
            part[2] > 0.0 && part[0] >= list[0] && part[0] + part[2] <= list[0] + list[2] + 0.5,
            "{key} {part:?} in {list:?} at {size:?}"
        );
    }
}

#[test]
fn the_bar_fits_the_smallest_window_and_beside_a_thread() {
    let mut rt = opened(CHANNEL);
    assert_bar_fits(&mut rt, theme::MIN_WINDOW);
    let ts = rt.state.view_state().messages.last().unwrap().ts.clone();
    rt.state.notification_clicked(CHANNEL, Some(&ts));
    wait(&mut rt, "the thread", |s| s.view_state().thread.is_some());
    // Narrower than this, the thread takes the channel's place.
    assert_bar_fits(&mut rt, (1200.0, 800.0));
}

/// Jumps to the day `days` after the last chip's with its calendar.
fn jump_days(rt: &mut Runtime<State>, days: i64) {
    let (chip, _) = rt
        .elements()
        .into_iter()
        .filter(|e| !e.exiting)
        .filter_map(|e| Some((e.key.clone()?, e.rect)))
        .rfind(|(k, _)| k.starts_with("jump-day-"))
        .expect("a day chip");
    click(rt, &chip);
    settle(rt);
    click(rt, "day-jump-date");
    settle(rt);
    // The calendar opens on the chip's day.
    let secs = chip.rsplit('-').next().unwrap().split('.').next().unwrap();
    let secs: i64 = secs.parse().unwrap();
    let day = chrono::DateTime::from_timestamp(secs + days * 86_400, 0).unwrap();
    let seq = rt.state.view_state().day_scroll.as_ref().map(|d| d.seq);
    click(rt, &format!("day-calendar-day-{}", day.format("%Y-%m-%d")));
    let deadline = Instant::now() + Duration::from_secs(20);
    while rt.state.view_state().day_scroll.as_ref().map(|d| d.seq) == seq {
        assert!(Instant::now() < deadline, "no day scroll");
        std::thread::sleep(Duration::from_millis(10));
        rt.update(|s, tx| s.wake_refresh(tx, false));
    }
    rt.invalidate();
    settle(rt);
}

#[test]
fn a_day_jump_lands_below_the_bar() {
    let mut rt = opened(CHANNEL);
    // All 300 unread are of the newest day: mark one of the day before unread.
    jump_days(&mut rt, -1);
    let list = info(&rt, "message-list").unwrap().rect;
    let [x, y, w, h] = rt
        .state
        .view_state()
        .messages
        .iter()
        .filter_map(|m| info(&rt, &m.ts))
        .find(|e| e.rect[1] > list[1] + 100.0)
        .expect("a row in view")
        .rect;
    rt.physical_input(PhysicalInput::Modifiers(Mods::ALT));
    rt.pointer_move(x + w / 2.0, y + h / 2.0);
    rt.pointer_down(x + w / 2.0, y + h / 2.0);
    rt.pointer_up(x + w / 2.0, y + h / 2.0);
    rt.physical_input(PhysicalInput::Modifiers(Mods::NONE));
    wait(&mut rt, "marked", |s| {
        let messages = &s.view_state().messages;
        messages
            .iter()
            .any(|m| m.new_divider && m.ts < messages.last().unwrap().ts)
    });
    jump_days(&mut rt, 1);
    let to = rt
        .state
        .view_state()
        .day_scroll
        .clone()
        .unwrap()
        .to
        .unwrap();
    let bar = info(&rt, "unread-bar").expect("still unread above").rect;
    let row = info(&rt, &to).expect("the day's first message").rect;
    // The day's chip is whole below the bar and the message starts below the chip.
    let chip = info(&rt, &format!("jump-day-{to}")).expect("its chip").rect;
    assert!(chip[1] >= bar[1] + bar[3], "{chip:?} under {bar:?}");
    assert!(row[1] >= chip[1] + chip[3], "{chip:?} on {row:?}");
}
