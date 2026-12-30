//! The bar over a channel with unread messages above the view: a click goes to the first
//! unread and "Mark as read" reads the channel. The bar leaves either way. Headless, on demo data.

use crate::support;
use rune::{Mods, PhysicalInput, Runtime};
use rusty_slack::ui::{State, theme};
use slack_core::Command;
use std::time::{Duration, Instant};
use support::{count, demo_runtime, has_key, info, message_rows, settle, step, wait};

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

/// Jumps to the day `days` after the last chip's with its calendar. The app does not see core's
/// answers on the way: with a first unread on screen, the bar would go before the jump.
fn jump_days(rt: &mut Runtime<State>, days: i64) {
    let (chip, _) = rt
        .elements()
        .into_iter()
        .filter(|e| !e.exiting)
        .filter_map(|e| Some((e.key.clone()?, e.rect)))
        .rfind(|(k, _)| k.starts_with("jump-day-"))
        .expect("a day chip");
    click(rt, &chip);
    support::settle_frames(rt);
    click(rt, "day-jump-date");
    support::settle_frames(rt);
    // The calendar opens on the chip's day.
    let shown: chrono::NaiveDate = chip.strip_prefix("jump-day-").unwrap().parse().unwrap();
    let day = shown + chrono::Duration::days(days);
    let seq = rt.state.view_state().day_scroll.as_ref().map(|d| d.seq);
    click(rt, &format!("day-calendar-day-{}", day.format("%Y-%m-%d")));
    let deadline = Instant::now() + Duration::from_secs(20);
    while rt.state.view_state().day_scroll.as_ref().map(|d| d.seq) == seq {
        assert!(Instant::now() < deadline, "no day scroll");
        std::thread::sleep(Duration::from_millis(10));
        rt.update(|s, tx| s.wake_refresh(tx, false));
    }
    rt.invalidate();
    support::settle_frames(rt);
}

#[test]
fn a_day_jump_lands_below_the_bar() {
    let mut rt = opened(CHANNEL);
    // All 300 unread are of the newest day: mark one of the day before unread.
    jump_days(&mut rt, -1);
    let list = info(&rt, "message-list").unwrap().rect;
    let (ts, [x, y, _, h]) = rt
        .state
        .view_state()
        .messages
        .iter()
        .filter_map(|m| Some((m.ts.clone(), info(&rt, &m.ts)?)))
        .find(|(_, e)| e.rect[1] > list[1] + 100.0)
        .map(|(ts, e)| (ts, e.rect))
        .expect("a row in view");
    rt.state.record_commands();
    rt.physical_input(PhysicalInput::Modifiers(Mods::ALT));
    // In the gutter: a link or a reply bar in the row takes its own press.
    rt.pointer_move(x + 4.0, y + h / 2.0);
    rt.pointer_down(x + 4.0, y + h / 2.0);
    rt.pointer_up(x + 4.0, y + h / 2.0);
    rt.physical_input(PhysicalInput::Modifiers(Mods::NONE));
    rt.frame(1.0 / 60.0);
    let marked = Command::MarkUnread {
        channel: CHANNEL.into(),
        ts,
    };
    assert!(rt.state.sent_commands().contains(&marked));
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
    let rows = &rt.state.view_state().messages;
    let day = rows
        .iter()
        .find(|m| m.ts == to)
        .and_then(|m| m.day)
        .unwrap();
    let chip = info(&rt, &format!("jump-day-{day}"))
        .expect("its chip")
        .rect;
    assert!(chip[1] >= bar[1] + bar[3], "{chip:?} under {bar:?}");
    assert!(row[1] >= chip[1] + chip[3], "{chip:?} on {row:?}");
}

/// A DM that starts unread.
const DM: &str = "DDEMO1";

/// [`DM`] read, opened again and at its end in a focused window, with neither bar nor "New" line.
fn caught_up() -> Runtime<State> {
    let mut rt = demo_runtime();
    let unread = |s: &State| {
        let mut rows = s.view_state().sections.iter().flat_map(|s| &s.rows);
        rows.any(|r| r.id == DM && r.unread)
    };
    // Its read cursor is set as it opens again: the "New" line then follows any newer message.
    for id in [DM, "DDEMO2", DM] {
        rt.state.open_channel(id);
        wait(&mut rt, "the conversation", |s| {
            let v = s.view_state();
            v.selected.as_deref() == Some(id) && !v.messages.is_empty()
        });
        // Drawn now, so its end was reported.
        wait(&mut rt, "the read mark", |s| !unread(s));
    }
    assert_eq!(new_line(&rt), None);
    rt
}

fn new_line(rt: &Runtime<State>) -> Option<String> {
    let rows = &rt.state.view_state().messages;
    rows.iter().find(|m| m.new_divider).map(|m| m.ts.clone())
}

/// The link drops, `n` messages are missed, and it is back. Runs frames until the rows are in and
/// core has its answer, `each` after every one. Returns the first missed message.
fn miss(rt: &mut Runtime<State>, n: usize, each: impl Fn(&Runtime<State>)) -> String {
    let before = rt.state.view_state().messages.len();
    rt.state.demo_miss(n);
    let deadline = Instant::now() + Duration::from_secs(20);
    let mut asked = false;
    loop {
        assert!(
            Instant::now() < deadline,
            "the missed messages do not settle"
        );
        std::thread::sleep(Duration::from_millis(5));
        rt.update(|s, tx| s.wake_refresh(tx, false));
        step(rt, 1.0 / 60.0);
        each(rt);
        let v = rt.state.view_state();
        asked |= v.rows_asked.is_some();
        if asked && v.rows_asked.is_none() {
            break;
        }
    }
    settle(rt);
    each(rt);
    let rows = &rt.state.view_state().messages;
    assert_eq!(rows.len(), before + n);
    rows[before].ts.clone()
}

#[test]
fn a_long_miss_at_the_end_shows_the_bar_and_the_line() {
    let mut rt = caught_up();
    let first = miss(&mut rt, 40, |_| ());
    assert_eq!(new_line(&rt), Some(first.clone()));
    let bar = rt.state.view_state().unread_bar.clone().unwrap();
    assert_eq!((bar.first, bar.count), (Some(first), 40));
    assert!(has_key(&rt, "unread-bar"));
    let last = rt.state.view_state().messages.last().unwrap().ts.clone();
    assert!(info(&rt, &last).is_some(), "still at the end");
}

#[test]
fn a_short_miss_in_view_shows_neither_in_any_frame() {
    let mut rt = caught_up();
    miss(&mut rt, 2, |rt| {
        assert!(!has_key(rt, "unread-bar"));
        assert_eq!(new_line(rt), None);
    });
}

/// The message rows drawn wholly inside the list.
fn in_view(rt: &Runtime<State>) -> Vec<(String, [f32; 4])> {
    let [_, top, _, h] = info(rt, "message-list").unwrap().rect;
    let mut rows = message_rows(rt);
    rows.retain(|(_, r)| r[1] >= top && r[1] + r[3] <= top + h);
    rows
}

/// Also when an older "New" line, above the view, goes as the line starts again below it.
#[test]
fn a_miss_below_the_view_starts_the_line_and_moves_nothing() {
    let mut rt = caught_up();
    // Long enough to scroll.
    let old = miss(&mut rt, 60, |_| ());
    click(&mut rt, "unread-bar-mark");
    wait(&mut rt, "no bar", |s| s.view_state().unread_bar.is_none());
    for _ in 0..3 {
        rt.wheel(700.0, 300.0, 200.0);
        step(&mut rt, 1.0 / 60.0);
    }
    settle(&mut rt);
    let rows = in_view(&rt);
    let last = &rt.state.view_state().messages.last().unwrap().ts;
    assert!(rows.len() > 5 && rows.iter().all(|(ts, _)| *ts != old && ts != last));
    let first = miss(&mut rt, 3, |_| ());
    assert_eq!(new_line(&rt), Some(first));
    assert!(!has_key(&rt, "unread-bar"));
    assert_eq!(in_view(&rt), rows);
}
