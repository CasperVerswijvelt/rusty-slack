//! Jump to a day: the first message at or after its local start, no highlight, newer pages
//! after it, and the latest again when the channel opens.

use crate::sync_support::*;
use chrono::{DateTime, TimeZone, Utc};
use slack_api::{HistoryPage, Message};
use slack_core::*;

/// 2026-01-01 00:00 UTC.
const BASE: i64 = 1_767_225_600;
const DAY: i64 = 86_400;

/// The ts of message `i` of a [`days`] history: one a day, at 10:00 UTC, from 2026-01-01.
fn ts_at(i: usize) -> String {
    format!("{}.000100", BASE + i as i64 * DAY + 36_000)
}

fn days(n: usize) -> Vec<Message> {
    (0..n)
        .map(|i| api_msg(&ts_at(i), "U1", &format!("m{i}")))
        .collect()
}

/// Noon UTC on day `i` (day 0 is 2026-01-01).
fn noon(i: i64) -> DateTime<Utc> {
    Utc.timestamp_opt(BASE + i * DAY + 43_200, 0).unwrap()
}

fn shown(v: &ViewState) -> Vec<usize> {
    v.messages
        .iter()
        .map(|r| {
            let secs: i64 = r.ts.split('.').next().unwrap().parse().unwrap();
            ((secs - BASE) / DAY) as usize
        })
        .collect()
}

fn go(core: &Core, target: JumpTarget, now: DateTime<Utc>) {
    core.send(Command::JumpToDate {
        channel: "C1".into(),
        target,
        now,
        tz: chrono_tz::Tz::UTC,
    });
}

/// C1 open on its latest page, 200 days of history.
fn opened(n: usize) -> (Core, std::sync::mpsc::Receiver<()>, Calls) {
    let mut f = fake(AuthResult::Ok);
    f.full.insert("C1".into(), days(n));
    let calls = f.range_calls.clone();
    let (core, rx) = ready(f);
    core.send(Command::OpenChannel("C1".into()));
    wait_for(&core, &rx, |v| {
        v.selected.as_deref() == Some("C1") && !v.messages.is_empty()
    });
    (core, rx, calls)
}

type Calls = std::sync::Arc<std::sync::Mutex<Vec<String>>>;

#[test]
fn a_day_outside_the_window_loads_from_its_first_message() {
    let (core, rx, calls) = opened(300);
    let latest = core.view().messages.len();
    assert!(latest < 300);
    // Today is day 150; last week is day 143.
    go(&core, JumpTarget::LastWeek, noon(150));
    let v = wait_for(&core, &rx, |v| v.day_scroll.is_some());
    // 25 before the day, 25 from it on.
    assert_eq!(shown(&v), (118..=167).collect::<Vec<_>>());
    assert_eq!(v.day_scroll.as_ref().unwrap().to, Some(ts_at(143)));
    assert_eq!(v.highlight, None);
    assert!(v.has_older && v.has_newer);
    let anchor = format!("{}.999999", BASE + 143 * DAY - 1);
    let calls = calls.lock().unwrap();
    assert!(
        calls.contains(&format!("C1 - {anchor} true 25")),
        "{calls:?}"
    );
    // `oldest` alone, not inclusive of the anchor: the messages right after it.
    assert!(
        calls.contains(&format!("C1 {anchor} - false 25")),
        "{calls:?}"
    );
}

#[test]
fn a_day_without_messages_goes_to_the_next_one() {
    let mut f = fake(AuthResult::Ok);
    // Days 0..50 and 53..100: nothing on 2026-02-21 to 23.
    let all: Vec<Message> = days(100)
        .into_iter()
        .enumerate()
        .filter(|(i, _)| !(50..53).contains(i))
        .map(|(_, m)| m)
        .collect();
    f.full.insert("C1".into(), all);
    let (core, rx) = ready(f);
    core.send(Command::OpenChannel("C1".into()));
    wait_for(&core, &rx, |v| !v.messages.is_empty());
    go(&core, JumpTarget::Day(d(2026, 2, 22)), noon(99));
    let v = wait_for(&core, &rx, |v| v.day_scroll.is_some());
    assert_eq!(v.day_scroll.as_ref().unwrap().to, Some(ts_at(53)));
}

fn d(y: i32, m: u32, day: u32) -> chrono::NaiveDate {
    chrono::NaiveDate::from_ymd_opt(y, m, day).unwrap()
}

#[test]
fn nothing_on_or_after_the_day_goes_to_the_bottom() {
    let (core, rx, _) = opened(100);
    // Today is day 120: no message since day 99. The latest page shows, scrolled to its end.
    go(&core, JumpTarget::Today, noon(120));
    let v = wait_for(&core, &rx, |v| v.day_scroll.is_some());
    assert_eq!(v.day_scroll.as_ref().unwrap().to, None);
    assert!(!v.has_newer);
    assert_eq!(shown(&v).last(), Some(&99));
}

#[test]
fn the_very_beginning_loads_the_oldest_messages_in_one_call() {
    let (core, rx, calls) = opened(300);
    go(&core, JumpTarget::Beginning, noon(150));
    let v = wait_for(&core, &rx, |v| v.day_scroll.is_some());
    assert_eq!(shown(&v), (0..=24).collect::<Vec<_>>());
    assert_eq!(v.day_scroll.as_ref().unwrap().to, Some(ts_at(0)));
    assert!(!v.has_older && v.has_newer);
    let calls = calls.lock().unwrap();
    // Slack reads `oldest=0` as unbounded, so the ask is just after zero.
    assert!(
        calls.contains(&"C1 0.000001 - false 25".to_string()),
        "{calls:?}"
    );
    assert_eq!(calls.len(), 2, "no paging through the history: {calls:?}");
}

#[test]
fn a_loaded_day_only_scrolls() {
    let (core, rx, calls) = opened(300);
    let before = calls.lock().unwrap().len();
    let v = core.view();
    let last = *shown(&v).last().unwrap();
    // Yesterday is inside the loaded latest page.
    go(&core, JumpTarget::Yesterday, noon(last as i64));
    let v = wait_for(&core, &rx, |v| v.day_scroll.is_some());
    assert_eq!(v.day_scroll.as_ref().unwrap().to, Some(ts_at(last - 1)));
    assert_eq!(calls.lock().unwrap().len(), before, "no fetch");
    assert_eq!(shown(&v).last(), Some(&last));
}

#[test]
fn each_jump_is_a_new_scroll() {
    let (core, rx, _) = opened(300);
    let last = *shown(&core.view()).last().unwrap();
    go(&core, JumpTarget::Yesterday, noon(last as i64));
    let first = wait_for(&core, &rx, |v| v.day_scroll.is_some())
        .day_scroll
        .clone()
        .unwrap();
    go(&core, JumpTarget::Yesterday, noon(last as i64));
    let second = wait_for(&core, &rx, |v| {
        v.day_scroll.as_ref().is_some_and(|s| s.seq != first.seq)
    })
    .day_scroll
    .clone()
    .unwrap();
    assert_eq!(second.to, first.to);
}

#[test]
fn newer_pages_load_after_a_day_jump_and_opening_returns_to_the_latest() {
    let (core, rx, _) = opened(300);
    go(&core, JumpTarget::Day(d(2026, 2, 1)), noon(250));
    let v = wait_for(&core, &rx, |v| v.day_scroll.is_some());
    assert!(v.has_newer);
    let n = v.messages.len();
    core.send(Command::LoadNewer {
        channel: "C1".into(),
    });
    let v = wait_for(&core, &rx, |v| v.messages.len() > n);
    assert_eq!(*shown(&v).last().unwrap(), 31 + 25 + 100 - 1);

    core.send(Command::OpenChannel("C1".into()));
    let v = wait_for(&core, &rx, |v| !v.has_newer && v.day_scroll.is_none());
    assert_eq!(shown(&v).last(), Some(&299));
}

#[test]
fn a_failed_load_keeps_the_rows_and_shows_the_error() {
    let mut f = fake(AuthResult::Ok);
    f.full.insert("C1".into(), days(300));
    f.range_errors.insert("C1".into());
    let (core, rx) = ready(f);
    core.send(Command::OpenChannel("C1".into()));
    let open = wait_for(&core, &rx, |v| !v.messages.is_empty());
    go(&core, JumpTarget::Day(d(2026, 2, 1)), noon(250));
    let v = wait_for(&core, &rx, |v| matches!(v.status, Status::Error(_)));
    assert_eq!(shown(&v), shown(&open));
    assert_eq!(v.day_scroll, None);
    assert!(!v.has_newer);
}

#[test]
fn a_day_before_the_channel_existed_goes_to_its_first_message() {
    let (core, rx, _) = opened(300);
    // The calendar has no lower bound until the creation date is known: 2025-06-01 is months
    // before the first message.
    go(&core, JumpTarget::Day(d(2025, 6, 1)), noon(250));
    let v = wait_for(&core, &rx, |v| v.day_scroll.is_some());
    assert_eq!(v.day_scroll.as_ref().unwrap().to, Some(ts_at(0)));
    assert_eq!(shown(&v).first(), Some(&0));
    assert!(!v.has_older && v.has_newer);
    assert!(!matches!(v.status, Status::Error(_)), "{:?}", v.status);
}

/// A history refetch (launch sync, reconnect) that lands while the jump's window loads must not
/// replace the window's request: the jump still scrolls and `loading` ends.
#[test]
fn a_refetch_during_the_load_does_not_drop_the_jump() {
    use std::sync::Arc;
    use std::sync::atomic::Ordering;
    use std::time::{Duration, Instant};
    use tokio::sync::Semaphore;
    let mut f = fake(AuthResult::Ok);
    let all = days(300);
    f.full.insert("C1".into(), all.clone());
    let range = Arc::new(Semaphore::new(0));
    f.range_gate = Some(range.clone());
    let queue = f.history_queue.clone();
    let done = f.history_done.clone();
    let calls = f.range_calls.clone();
    let (core, rx) = ready(f);
    core.send(Command::OpenChannel("C1".into()));
    wait_for(&core, &rx, |v| !v.messages.is_empty());

    go(&core, JumpTarget::Day(d(2026, 2, 1)), noon(250));
    let wait = |what: &dyn Fn() -> bool| {
        let deadline = Instant::now() + Duration::from_secs(10);
        while !what() {
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(5));
        }
    };
    // Both range calls of the window are waiting at the gate.
    wait(&|| calls.lock().unwrap().len() == 2);
    queue.lock().unwrap().push_back((
        Arc::new(Semaphore::new(1)),
        HistoryPage {
            messages: all[100..].iter().rev().cloned().collect(),
            has_more: true,
            next_cursor: None,
        },
    ));
    core.send(Command::Refresh);
    wait(&|| done.load(Ordering::SeqCst) >= 1);
    range.add_permits(2);
    let v = wait_for(&core, &rx, |v| v.day_scroll.is_some());
    assert_eq!(v.day_scroll.as_ref().unwrap().to, Some(ts_at(31)));
    assert_eq!(shown(&v).first(), Some(&6));
}

/// C1 open and unread, then `count` day jumps in flight one after the other: each one's two
/// range calls wait at the gate and fail once it lets them through.
fn failing_jumps(count: usize) -> Failing {
    use std::sync::Arc;
    use tokio::sync::Semaphore;
    let mut f = fake(AuthResult::Ok);
    f.full.insert("C1".into(), days(300));
    f.counts = slack_api::Counts {
        channels: vec![slack_api::ConversationCounts {
            id: "C1".into(),
            has_unreads: true,
            mention_count: 0,
            latest: Some(ts_at(299)),
            last_read: Some(ts_at(10)),
        }],
        mpims: vec![],
        ims: vec![],
        threads: Default::default(),
    };
    f.range_errors.insert("C1".into());
    let gate = Arc::new(Semaphore::new(0));
    f.range_gate = Some(gate.clone());
    let (calls, writes) = (f.range_calls.clone(), writes_of(&f));
    let (core, rx) = ready(f);
    core.send(Command::OpenChannel("C1".into()));
    wait_for(&core, &rx, |v| !v.messages.is_empty());
    for n in 0..count {
        go(&core, JumpTarget::Day(d(2026, 2, 1 + n as u32)), noon(250));
        wait_until(|| calls.lock().unwrap().len() == 2 * (n + 1));
    }
    Failing {
        core,
        rx,
        gate,
        writes,
    }
}

struct Failing {
    core: Core,
    rx: std::sync::mpsc::Receiver<()>,
    gate: std::sync::Arc<tokio::sync::Semaphore>,
    writes: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
}

fn wait_until(what: impl Fn() -> bool) {
    use std::time::{Duration, Instant};
    let deadline = Instant::now() + Duration::from_secs(10);
    while !what() {
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn send_hi(core: &Core) {
    core.send(Command::Send {
        channel: "C1".into(),
        thread_ts: None,
        text: "hi".into(),
        broadcast: false,
    });
}

/// A jump changes what the list is only when it succeeds: a message sent while its window
/// loads joins the rows at once, and is still there when the load fails.
#[test]
fn a_message_sent_during_a_failing_jump_shows() {
    let Failing { core, rx, gate, .. } = failing_jumps(1);
    send_hi(&core);
    let v = wait_for(&core, &rx, |v| {
        v.messages
            .iter()
            .any(|r| r.ts == posted_ts(0) && r.send_state == SendState::Sent)
    });
    assert!(!v.has_newer);
    gate.add_permits(2);
    let v = wait_for(&core, &rx, |v| matches!(v.status, Status::Error(_)));
    assert!(v.messages.iter().any(|r| r.ts == posted_ts(0)));
    assert!(!v.has_newer);
}

/// Two jumps in flight that both fail leave the list as it was: a later message shows and,
/// seen, is marked read.
#[test]
fn two_failing_overlapping_jumps_leave_the_latest_live() {
    let Failing {
        core,
        rx,
        gate,
        writes,
    } = failing_jumps(2);
    gate.add_permits(4);
    wait_for(&core, &rx, |v| matches!(v.status, Status::Error(_)));
    send_hi(&core);
    let v = wait_for(&core, &rx, |v| {
        v.messages.iter().any(|r| r.ts == posted_ts(0))
    });
    assert!(!v.has_newer);
    core.send(Command::ViewedLatest {
        channel: "C1".into(),
    });
    wait_until(|| {
        writes
            .lock()
            .unwrap()
            .contains(&format!("mark C1 {}", posted_ts(0)))
    });
}
