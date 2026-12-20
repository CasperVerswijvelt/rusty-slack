//! Jump to a message: windows, highlight and newer pages.

mod sync_support;

use slack_api::{ConversationCounts, Counts, HistoryPage, Message};
use slack_core::*;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};
use sync_support::*;
use tokio::sync::Semaphore;

/// The ts of message `i` of a [`history_of`] history.
fn ts_at(i: usize) -> String {
    format!("{}.000100", 1_700_000_000 + i * 60)
}

/// `n` messages a minute apart, texts "m0" to "m<n-1>", oldest first.
fn history_of(n: usize) -> Vec<Message> {
    (0..n)
        .map(|i| api_msg(&ts_at(i), "U1", &format!("m{i}")))
        .collect()
}

fn jump_to(core: &Core, channel: &str, ts: &str, thread_ts: Option<&str>) {
    core.send(Command::JumpToMessage {
        channel: channel.into(),
        ts: ts.into(),
        thread_ts: thread_ts.map(Into::into),
    });
}

/// The ts of the shown rows, as indexes into a [`history_of`] history.
fn shown(v: &ViewState) -> Vec<usize> {
    v.messages
        .iter()
        .map(|r| {
            let secs: usize = r.ts.split('.').next().unwrap().parse().unwrap();
            (secs - 1_700_000_000) / 60
        })
        .collect()
}

fn window_loaded(v: &ViewState, channel: &str) -> bool {
    v.selected.as_deref() == Some(channel) && !v.messages.is_empty()
}

#[test]
fn jump_loads_window_around_ts_and_sets_highlight() {
    let mut f = fake(AuthResult::Ok);
    f.full.insert("C1".into(), history_of(100));
    let calls = f.range_calls.clone();
    let (core, rx) = ready(f);

    jump_to(&core, "C1", &ts_at(50), None);
    let v = wait_for(&core, &rx, |v| window_loaded(v, "C1"));
    assert_eq!(shown(&v), (26..=75).collect::<Vec<_>>());
    assert_eq!(v.highlight, Some(("C1".into(), ts_at(50))));
    assert_eq!(v.thread_highlight, None);
    assert!(v.has_older && v.has_newer);
    assert_eq!(v.channel_title, "#general");
    let calls = calls.lock().unwrap();
    assert!(
        calls.contains(&format!("C1 - {} true 25", ts_at(50))),
        "{calls:?}"
    );
    assert!(
        calls.contains(&format!("C1 {} - false 25", ts_at(50))),
        "{calls:?}"
    );

    core.send(Command::HighlightSeen {
        pane: HighlightPane::Channel,
    });
    let v = wait_for(&core, &rx, |v| v.highlight.is_none());
    assert_eq!(shown(&v).len(), 50);
}

#[test]
fn jump_to_reply_opens_thread_with_highlight() {
    let mut f = fake(AuthResult::Ok);
    let mut all = history_of(100);
    all[50].reply_count = 1;
    all[50].thread_ts = Some(ts_at(50));
    f.full.insert("C1".into(), all.clone());
    let reply_ts = "1700003030.000100";
    let reply = Message {
        thread_ts: Some(ts_at(50)),
        ..api_msg(reply_ts, "U2", "the reply")
    };
    f.threads.insert(
        ts_at(50),
        vec![HistoryPage {
            messages: vec![all[50].clone(), reply],
            has_more: false,
            next_cursor: None,
        }],
    );
    let (core, rx) = ready(f);

    jump_to(&core, "C1", reply_ts, Some(&ts_at(50)));
    let v = wait_for(&core, &rx, |v| {
        window_loaded(v, "C1") && v.thread.as_ref().is_some_and(|t| t.rows.len() == 2)
    });
    assert_eq!(shown(&v), (26..=75).collect::<Vec<_>>());
    assert_eq!(v.highlight, Some(("C1".into(), ts_at(50))));
    assert_eq!(v.thread_highlight.as_deref(), Some(reply_ts));
    let t = v.thread.as_ref().unwrap();
    assert_eq!(t.root_ts, ts_at(50));
    assert_eq!(t.rows[1].ts, reply_ts);
}

/// A fake with a thread on message 50 holding one reply, `REPLY_TS`.
fn threaded_fake(with_reply: bool) -> Fake {
    let mut f = fake(AuthResult::Ok);
    let mut all = history_of(100);
    all[50].reply_count = 1;
    all[50].thread_ts = Some(ts_at(50));
    f.full.insert("C1".into(), all.clone());
    let mut messages = vec![all[50].clone()];
    if with_reply {
        messages.push(Message {
            thread_ts: Some(ts_at(50)),
            ..api_msg(REPLY_TS, "U2", "the reply")
        });
    }
    f.threads.insert(
        ts_at(50),
        vec![HistoryPage {
            messages,
            has_more: false,
            next_cursor: None,
        }],
    );
    f
}

const REPLY_TS: &str = "1700003030.000100";

fn reply_jumped(core: &Core, rx: &Receiver<()>) -> Arc<ViewState> {
    jump_to(core, "C1", REPLY_TS, Some(&ts_at(50)));
    wait_for(core, rx, |v| {
        window_loaded(v, "C1") && v.thread.as_ref().is_some_and(|t| t.rows.len() == 2)
    })
}

#[test]
fn close_thread_clears_thread_highlight() {
    let (core, rx) = ready(threaded_fake(true));
    let v = reply_jumped(&core, &rx);
    assert_eq!(v.thread_highlight.as_deref(), Some(REPLY_TS));

    core.send(Command::CloseThread);
    let v = wait_for(&core, &rx, |v| v.thread.is_none());
    assert_eq!(v.thread_highlight, None);
    // Opening it again does not flash the reply.
    core.send(Command::OpenThread {
        channel: "C1".into(),
        ts: ts_at(50),
    });
    let v = wait_for(&core, &rx, |v| {
        v.thread.as_ref().is_some_and(|t| t.rows.len() == 2)
    });
    assert_eq!(v.thread_highlight, None);
}

#[test]
fn highlight_seen_clears_only_that_pane() {
    let (core, rx) = ready(threaded_fake(true));
    reply_jumped(&core, &rx);

    core.send(Command::HighlightSeen {
        pane: HighlightPane::Thread,
    });
    let v = wait_for(&core, &rx, |v| v.thread_highlight.is_none());
    assert_eq!(v.highlight, Some(("C1".into(), ts_at(50))));

    core.send(Command::HighlightSeen {
        pane: HighlightPane::Channel,
    });
    let v = wait_for(&core, &rx, |v| v.highlight.is_none());
    assert_eq!(v.thread_highlight, None);
}

/// Releases one gated thread fetch and waits for its end. A thread open settles, then
/// publishes once: the first publish after the release is that final one.
fn finish_fetch(gate: &Semaphore, rx: &Receiver<()>) {
    while rx.try_recv().is_ok() {}
    gate.add_permits(1);
    rx.recv_timeout(Duration::from_secs(10))
        .expect("the fetch ended with a publish");
}

#[test]
fn stale_thread_fetch_keeps_newer_jump_highlight() {
    let gate = Arc::new(Semaphore::new(0));
    let mut f = threaded_fake(true);
    f.replies_gate = Some(gate.clone());
    let started = f.replies_started.clone();
    let (core, rx) = ready(f);

    // Thread C opens, its fetch is slow.
    core.send(Command::OpenThread {
        channel: "C1".into(),
        ts: ts_at(10),
    });
    while started.load(Ordering::SeqCst) < 1 {
        std::thread::yield_now();
    }
    // A jump to a reply in thread A.
    jump_to(&core, "C1", REPLY_TS, Some(&ts_at(50)));
    wait_for(&core, &rx, |v| {
        v.thread_highlight.as_deref() == Some(REPLY_TS)
    });
    while started.load(Ordering::SeqCst) < 2 {
        std::thread::yield_now();
    }
    // C's fetch ends first.
    finish_fetch(&gate, &rx);
    assert_eq!(core.view().thread_highlight.as_deref(), Some(REPLY_TS));
    // A's fetch brings the reply.
    gate.add_permits(1);
    let v = wait_for(&core, &rx, |v| {
        v.thread.as_ref().is_some_and(|t| t.rows.len() == 2)
    });
    assert_eq!(v.thread_highlight.as_deref(), Some(REPLY_TS));
}

#[test]
fn second_jump_same_thread_keeps_highlight() {
    const REPLY_2: &str = "1700003040.000100";
    let gate = Arc::new(Semaphore::new(0));
    let mut f = threaded_fake(true);
    f.replies_gate = Some(gate.clone());
    let started = f.replies_started.clone();
    let root = f.threads[&ts_at(50)][0].messages[0].clone();
    let first = f.threads[&ts_at(50)][0].messages.clone();
    let reply_2 = Message {
        thread_ts: Some(ts_at(50)),
        ..api_msg(REPLY_2, "U2", "second reply")
    };
    // The first fetch lacks the second reply, the second has it.
    f.replies_once.lock().unwrap().push_back(HistoryPage {
        messages: first.clone(),
        has_more: false,
        next_cursor: None,
    });
    f.threads.get_mut(&ts_at(50)).unwrap()[0].messages = vec![root, first[1].clone(), reply_2];
    let (core, rx) = ready(f);

    jump_to(&core, "C1", REPLY_TS, Some(&ts_at(50)));
    while started.load(Ordering::SeqCst) < 1 {
        std::thread::yield_now();
    }
    jump_to(&core, "C1", REPLY_2, Some(&ts_at(50)));
    wait_for(&core, &rx, |v| {
        v.thread_highlight.as_deref() == Some(REPLY_2)
    });
    while started.load(Ordering::SeqCst) < 2 {
        std::thread::yield_now();
    }
    // The first fetch ends without the second reply.
    finish_fetch(&gate, &rx);
    assert_eq!(core.view().thread_highlight.as_deref(), Some(REPLY_2));
    gate.add_permits(1);
    let v = wait_for(&core, &rx, |v| {
        v.thread.as_ref().is_some_and(|t| t.rows.len() == 3)
    });
    assert_eq!(v.thread_highlight.as_deref(), Some(REPLY_2));
}

#[test]
fn missing_parent_row_does_not_hold_thread_highlight() {
    // The thread comes back without the reply: nothing can flash there.
    let (core, rx) = ready(threaded_fake(false));
    jump_to(&core, "C1", REPLY_TS, Some(&ts_at(50)));
    let v = wait_for(&core, &rx, |v| {
        window_loaded(v, "C1") && v.thread.as_ref().is_some_and(|t| !t.rows.is_empty())
    });
    assert_eq!(v.thread_highlight, None);
    assert_eq!(v.highlight, Some(("C1".into(), ts_at(50))));

    // A window without the message holds no highlight either.
    jump_to(&core, "C1", "1700003000.000200", None);
    let v = wait_for(&core, &rx, |v| {
        window_loaded(v, "C1") && !v.messages.is_empty() && v.highlight.is_none()
    });
    assert_eq!(v.thread_highlight, None);
}

#[test]
fn jump_to_conversation_not_in_sidebar() {
    let mut f = fake(AuthResult::Ok);
    f.full.insert("C9".into(), history_of(10));
    f.search_pages.insert(
        ("lunch".into(), 1),
        search_page(
            vec![slack_api::SearchMatch {
                channel_name: Some("random".into()),
                ..search_match("C9", &ts_at(4), "U1", "lunch")
            }],
            1,
            1,
        ),
    );
    let (core, rx) = ready(f);
    search(&core, "lunch", 1);
    wait_for(&core, &rx, |v| search_done(v, "lunch"));

    jump_to(&core, "C9", &ts_at(4), None);
    let v = wait_for(&core, &rx, |v| window_loaded(v, "C9"));
    assert_eq!(shown(&v), (0..10).collect::<Vec<_>>());
    assert_eq!(v.channel_title, "#random");
    assert_eq!(v.composer_placeholder, "Message #random");
    assert!(!v.has_newer, "the window reaches the latest");
    assert!(!row_ids(&v).contains("C9"), "the sidebar does not gain it");

    // It opens like a sidebar conversation: threads open there.
    core.send(Command::OpenThread {
        channel: "C9".into(),
        ts: ts_at(4),
    });
    wait_for(&core, &rx, |v| v.thread.is_some());
    // Another conversation ends the visit.
    core.send(Command::OpenChannel("C1".into()));
    let v = wait_for(&core, &rx, |v| v.selected.as_deref() == Some("C1"));
    assert_eq!(v.channel_title, "#general");
}

#[test]
fn newer_pages_load_after_jump_until_latest() {
    let mut f = fake(AuthResult::Ok);
    f.full.insert("C1".into(), history_of(300));
    let (core, rx) = ready(f);

    jump_to(&core, "C1", &ts_at(10), None);
    let v = wait_for(&core, &rx, |v| window_loaded(v, "C1"));
    assert_eq!(shown(&v), (0..=35).collect::<Vec<_>>());
    assert!(!v.has_older && v.has_newer);

    let load = || {
        core.send(Command::LoadNewer {
            channel: "C1".into(),
        })
    };
    load();
    // A second ask while one loads fetches nothing more.
    load();
    let v = wait_for(&core, &rx, |v| v.messages.len() > 36);
    assert_eq!(shown(&v), (0..=135).collect::<Vec<_>>());
    assert!(v.has_newer);
    load();
    let v = wait_for(&core, &rx, |v| v.messages.len() > 136);
    assert_eq!(shown(&v), (0..=235).collect::<Vec<_>>());
    load();
    let v = wait_for(&core, &rx, |v| !v.has_newer);
    assert_eq!(shown(&v), (0..300).collect::<Vec<_>>());
    assert_eq!(v.highlight, Some(("C1".into(), ts_at(10))));
}

/// The shown rows are one run of a [`history_of`] history.
fn contiguous(v: &ViewState) -> bool {
    shown(v).windows(2).all(|w| w[1] == w[0] + 1)
}

#[test]
fn jump_after_half_contiguous_when_newest_first() {
    let mut f = fake(AuthResult::Ok);
    f.full.insert("C1".into(), history_of(1000));
    f.newest_first = true;
    let (core, rx) = ready(f);

    jump_to(&core, "C1", &ts_at(100), None);
    let v = wait_for(&core, &rx, |v| window_loaded(v, "C1"));
    let rows = shown(&v);
    assert!(contiguous(&v), "{rows:?}");
    assert_eq!(rows[0], 76);
    assert!(rows.contains(&101), "{rows:?}");
    assert!(v.has_newer);
}

#[test]
fn newer_page_contiguous_when_newest_first() {
    let mut f = fake(AuthResult::Ok);
    f.full.insert("C1".into(), history_of(300));
    f.newest_first = true;
    let (core, rx) = ready(f);

    jump_to(&core, "C1", &ts_at(10), None);
    let v = wait_for(&core, &rx, |v| window_loaded(v, "C1"));
    assert!(contiguous(&v) && v.has_newer);
    let mut pages = 0;
    while core.view().has_newer {
        let len = core.view().messages.len();
        core.send(Command::LoadNewer {
            channel: "C1".into(),
        });
        let v = wait_for(&core, &rx, |v| v.messages.len() > len || !v.has_newer);
        assert!(contiguous(&v), "{:?}", shown(&v));
        pages += 1;
        assert!(pages < 20);
    }
    assert_eq!(shown(&core.view()), (0..300).collect::<Vec<_>>());
}

/// Messages at these microsecond offsets from 1_700_000_000, oldest first.
fn history_at(offsets: &[u64]) -> Vec<Message> {
    offsets
        .iter()
        .map(|us| {
            let us = 1_700_000_000_000_000 + us;
            let ts = format!("{}.{:06}", us / 1_000_000, us % 1_000_000);
            api_msg(&ts, "U1", "m")
        })
        .collect()
}

fn shown_ts(v: &ViewState) -> Vec<String> {
    v.messages.iter().map(|r| r.ts.clone()).collect()
}

#[test]
fn after_dense_newest_first_finds_rows() {
    // 500 a day for a year and a month; the jump goes a year back.
    let step = 86_400_000_000 / 500;
    let all = history_at(&(0..500 * 395).map(|i| i * step).collect::<Vec<_>>());
    let ts: Vec<String> = all.iter().map(|m| m.ts.clone()).collect();
    let target = 500 * 30;
    let mut f = fake(AuthResult::Ok);
    f.full.insert("C1".into(), all);
    f.newest_first = true;
    let calls = f.range_calls.clone();
    let (core, rx) = ready(f);

    let before = calls.lock().unwrap().len();
    jump_to(&core, "C1", &ts[target], None);
    let v = wait_for(&core, &rx, |v| window_loaded(v, "C1"));
    assert_eq!(shown_ts(&v), ts[target - 24..=target + 25].to_vec());
    assert!(v.has_newer);
    // One call for the rows before the target, the rest for the rows after it.
    let n = calls.lock().unwrap().len() - before;
    assert!(n <= 1 + 12, "{n} calls");
}

#[test]
fn after_gives_up_without_dead_end() {
    // 51 a minute apart (the target is the 26th), then a burst whose gaps grow from 1us:
    // too dense near its start for 12 calls to find the messages right after the sparse run.
    let mut offsets: Vec<u64> = (0..51).map(|i| i * 60_000_000).collect();
    let burst = offsets[50] + 60_000_000;
    offsets.extend((0..20_000).map(|k| burst + (1000.0 * 1.001f64.powi(k)).round() as u64));
    let all = history_at(&offsets);
    let ts: Vec<String> = all.iter().map(|m| m.ts.clone()).collect();
    let mut f = fake(AuthResult::Ok);
    f.full.insert("C1".into(), all);
    f.newest_first = true;
    let calls = f.range_calls.clone();
    let (core, rx) = ready(f);

    jump_to(&core, "C1", &ts[25], None);
    let v = wait_for(&core, &rx, |v| window_loaded(v, "C1"));
    assert!(v.has_newer);
    let latest = ts[ts.len() - 100..].to_vec();
    let mut pages = 0;
    while core.view().has_newer {
        let rows = shown_ts(&core.view());
        assert_eq!(
            rows,
            ts[1..=rows.len()].to_vec(),
            "a run from the window start"
        );
        assert!(rows.len() > 25, "rows after the target");
        let before = calls.lock().unwrap().len();
        core.send(Command::LoadNewer {
            channel: "C1".into(),
        });
        let v = wait_for(&core, &rx, |v| {
            v.messages.len() > rows.len() || !v.has_newer
        });
        assert!(calls.lock().unwrap().len() - before <= 12);
        pages += 1;
        assert!(pages < 5);
        if !v.has_newer {
            // The search gave up: the conversation shows its latest messages.
            let v = wait_for(&core, &rx, |v| shown_ts(v) == latest);
            assert!(!v.has_newer);
        }
    }
    // Asking again calls Slack no more.
    let before = calls.lock().unwrap().len();
    core.send(Command::LoadNewer {
        channel: "C1".into(),
    });
    core.flush_drafts();
    assert_eq!(calls.lock().unwrap().len(), before);
    assert_eq!(shown_ts(&core.view()), latest);
}

#[test]
fn jump_give_up_returns_to_latest() {
    // 51 messages a minute apart, then a burst too dense right after the last of them for
    // the after search: a jump to that last one gives up at once.
    let mut offsets: Vec<u64> = (0..51).map(|i| i * 60_000_000).collect();
    let burst = offsets[50] + 60_000_000;
    offsets.extend((0..20_000).map(|k| burst + (1000.0 * 1.001f64.powi(k)).round() as u64));
    let all = history_at(&offsets);
    let ts: Vec<String> = all.iter().map(|m| m.ts.clone()).collect();
    let latest = ts[ts.len() - 100..].to_vec();
    let fake_with = |all: Vec<Message>| {
        let mut f = fake(AuthResult::Ok);
        f.full.insert("C1".into(), all);
        f.newest_first = true;
        f
    };

    // The jumped-to row is not among the latest: the highlight goes.
    let (core, rx) = ready(fake_with(all.clone()));
    jump_to(&core, "C1", &ts[50], None);
    let v = wait_for(&core, &rx, |v| {
        shown_ts(v) == latest && v.highlight.is_none() && !v.has_newer
    });
    assert_eq!(v.selected.as_deref(), Some("C1"));

    // The latest page holds it: the highlight stays.
    let f = fake_with(all.clone());
    let mut page: Vec<Message> = all[all.len() - 99..].to_vec();
    page.insert(0, all[50].clone());
    f.history_queue.lock().unwrap().push_back((
        Arc::new(Semaphore::new(1)),
        HistoryPage {
            messages: page.into_iter().rev().collect(),
            has_more: true,
            next_cursor: None,
        },
    ));
    let done = f.history_done.clone();
    let (core, rx) = ready(f);
    jump_to(&core, "C1", &ts[50], None);
    let deadline = Instant::now() + Duration::from_secs(10);
    while done.load(Ordering::SeqCst) < 1 {
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(5));
    }
    let v = wait_for(&core, &rx, |v| shown_ts(v).first() == Some(&ts[50]));
    core.flush_drafts();
    let v2 = core.view();
    assert_eq!(shown_ts(&v2), shown_ts(&v));
    assert!(!v2.has_newer);
    assert_eq!(v2.highlight, Some(("C1".into(), ts[50].clone())));
}

#[test]
fn refresh_during_jump_keeps_window_and_highlight() {
    let mut f = fake(AuthResult::Ok);
    let all = history_of(101);
    f.full.insert("C1".into(), all[..100].to_vec());
    let queue = f.history_queue.clone();
    let done = f.history_done.clone();
    let (core, rx) = ready(f);

    jump_to(&core, "C1", &ts_at(50), None);
    let v = wait_for(&core, &rx, |v| window_loaded(v, "C1"));
    assert_eq!(shown(&v), (26..=75).collect::<Vec<_>>());

    // The latest page now holds a newer message: the window must not take it.
    let gate = Arc::new(Semaphore::new(1));
    queue.lock().unwrap().push_back((
        gate,
        HistoryPage {
            messages: all[1..].iter().rev().cloned().collect(),
            has_more: true,
            next_cursor: None,
        },
    ));
    core.send(Command::Refresh);
    let deadline = Instant::now() + Duration::from_secs(10);
    while done.load(Ordering::SeqCst) < 1 {
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(5));
    }
    // The refetch finished before the next command ran.
    core.flush_drafts();
    let v = core.view();
    assert_eq!(shown(&v), (26..=75).collect::<Vec<_>>());
    assert_eq!(v.highlight, Some(("C1".into(), ts_at(50))));
    assert!(v.has_newer);
}

#[test]
fn jump_window_failure_falls_back_to_cached_latest() {
    let store = cached_store();
    let cached: Vec<_> = (90..100)
        .map(|i| cached_msg("C1", &ts_at(i), &format!("m{i}")))
        .collect();
    store.put_messages("C1", &cached).unwrap();
    let mut f = fake(AuthResult::Ok);
    f.range_errors.insert("C1".into());
    let (core, rx) = start(store, f);
    wait_for(&core, &rx, |v| v.status == Status::Ready);

    jump_to(&core, "C1", &ts_at(50), None);
    let v = wait_for(&core, &rx, |v| matches!(v.status, Status::Error(_)));
    assert_eq!(v.selected.as_deref(), Some("C1"));
    assert_eq!(shown(&v), (90..100).collect::<Vec<_>>());
    assert!(!v.has_newer);
    assert_eq!(v.highlight, None);
}

#[test]
fn mark_read_stops_at_loaded_end_after_jump() {
    let mut f = fake(AuthResult::Ok);
    f.full.insert("C1".into(), history_of(100));
    f.counts = Counts {
        channels: vec![ConversationCounts {
            id: "C1".into(),
            has_unreads: true,
            mention_count: 0,
            latest: Some(ts_at(99)),
            last_read: Some(ts_at(10)),
        }],
        mpims: vec![],
        ims: vec![],
        threads: Default::default(),
    };
    let writes = writes_of(&f);
    let (core, rx) = ready(f);

    jump_to(&core, "C1", &ts_at(50), None);
    wait_for(&core, &rx, |v| window_loaded(v, "C1"));
    core.send(Command::ViewedLatest {
        channel: "C1".into(),
    });
    std::thread::sleep(Duration::from_millis(1300));
    assert!(
        writes.lock().unwrap().is_empty(),
        "nothing past the loaded end is seen"
    );

    core.send(Command::MarkRead {
        channel: "C1".into(),
    });
    let v = wait_for(&core, &rx, |v| !v.sections[0].rows[0].unread);
    assert_eq!(v.sections[0].rows[0].id, "C1");
    let deadline = Instant::now() + Duration::from_secs(10);
    while writes.lock().unwrap().is_empty() {
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(*writes.lock().unwrap(), [format!("mark C1 {}", ts_at(75))]);
}

#[test]
fn jumped_window_not_cached_as_latest() {
    let store = cached_store();
    let cached: Vec<_> = (90..100)
        .map(|i| cached_msg("C1", &ts_at(i), &format!("m{i}")))
        .collect();
    store.put_messages("C1", &cached).unwrap();
    let mut f = fake(AuthResult::Ok);
    f.full.insert("C1".into(), history_of(100));
    f.history_gate = Some(Arc::new(Semaphore::new(0)));
    let (core, rx) = start(store, f);
    wait_for(&core, &rx, |v| v.status == Status::Ready);

    jump_to(&core, "C1", &ts_at(50), None);
    wait_for(&core, &rx, |v| window_loaded(v, "C1"));
    core.send(Command::LoadOlder);
    wait_for(&core, &rx, |v| v.messages.len() == 76);
    core.send(Command::LoadNewer {
        channel: "C1".into(),
    });
    let v = wait_for(&core, &rx, |v| !v.has_newer);
    assert_eq!(shown(&v), (0..100).collect::<Vec<_>>());

    // Opened again from the cache (Slack held back by the gate): only its old suffix.
    core.send(Command::OpenChannel("C2".into()));
    wait_for(&core, &rx, |v| v.selected.as_deref() == Some("C2"));
    core.send(Command::OpenChannel("C1".into()));
    let v = wait_for(&core, &rx, |v| v.selected.as_deref() == Some("C1"));
    assert_eq!(shown(&v), (90..100).collect::<Vec<_>>());
}

#[test]
fn stale_history_response_dropped() {
    let f = fake(AuthResult::Ok);
    let (first, second) = (Arc::new(Semaphore::new(0)), Arc::new(Semaphore::new(0)));
    let page = |n: usize| HistoryPage {
        messages: history_of(n).into_iter().rev().collect(),
        has_more: false,
        next_cursor: None,
    };
    f.history_queue
        .lock()
        .unwrap()
        .extend([(first.clone(), page(2)), (second.clone(), page(3))]);
    let queue = f.history_queue.clone();
    let done = f.history_done.clone();
    let (core, rx) = ready(f);

    core.send(Command::OpenChannel("C1".into()));
    wait_for(&core, &rx, |v| v.selected.as_deref() == Some("C1"));
    let deadline = Instant::now() + Duration::from_secs(10);
    while queue.lock().unwrap().len() > 1 {
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(5));
    }
    core.send(Command::Refresh);
    while !queue.lock().unwrap().is_empty() {
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(5));
    }
    // The newer request answers first, then the older one.
    second.add_permits(1);
    wait_for(&core, &rx, |v| v.messages.len() == 3);
    first.add_permits(1);
    while done.load(Ordering::SeqCst) < 2 {
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(5));
    }
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(shown(&core.view()), [0, 1, 2]);
}

#[test]
fn demo_jump_works() {
    let (core, rx) = demo_core(DemoWorkspace::Main);
    search(&core, "deploy", 1);
    let v = wait_for(&core, &rx, |v| search_done(v, "deploy"));
    let rows = v.search.as_ref().unwrap().rows.clone();
    let firehose = v.selected.clone().unwrap();
    let hit = rows
        .iter()
        .find(|r| r.channel_id != firehose && r.thread_ts.is_none())
        .expect("a result outside #firehose");

    jump_to(&core, &hit.channel_id, &hit.ts, None);
    let v = wait_for(&core, &rx, |v| window_loaded(v, &hit.channel_id));
    assert_eq!(v.highlight, Some((hit.channel_id.clone(), hit.ts.clone())));
    let at = v.messages.iter().position(|m| m.ts == hit.ts).unwrap();
    assert!(
        at < 25 && v.messages.len() - at <= 26,
        "{at} of {}",
        v.messages.len()
    );
    let mut pages = 0;
    while core.view().has_newer {
        let len = core.view().messages.len();
        core.send(Command::LoadNewer {
            channel: hit.channel_id.clone(),
        });
        wait_for(&core, &rx, |v| v.messages.len() > len || !v.has_newer);
        pages += 1;
        assert!(pages < 100);
    }
    let v = core.view();
    assert!(v.messages.windows(2).all(|w| w[0].ts < w[1].ts));

    // A reply opens its thread.
    if let Some(reply) = rows
        .iter()
        .find(|r| r.thread_ts.as_ref().is_some_and(|t| *t != r.ts))
    {
        jump_to(
            &core,
            &reply.channel_id,
            &reply.ts,
            reply.thread_ts.as_deref(),
        );
        let v = wait_for(&core, &rx, |v| {
            v.thread_highlight.as_deref() == Some(reply.ts.as_str())
                && v.thread
                    .as_ref()
                    .is_some_and(|t| t.rows.iter().any(|r| r.ts == reply.ts))
        });
        assert_eq!(
            v.highlight.as_ref().unwrap().1,
            *reply.thread_ts.as_ref().unwrap()
        );
    }
}
