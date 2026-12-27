//! Jump to a message: windows, highlight and newer pages.

use crate::sync_support::*;
use slack_api::{ConversationCounts, Counts, HistoryPage, Message};
use slack_core::*;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};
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
                files: Vec::new(),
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

/// Slack answers `oldest` alone with the messages right after it: one call per side.
#[test]
fn jump_after_uses_one_history_call() {
    let mut f = fake(AuthResult::Ok);
    f.full.insert("C1".into(), history_of(100));
    let calls = f.range_calls.clone();
    let (core, rx) = ready(f);
    let before = calls.lock().unwrap().len();

    jump_to(&core, "C1", &ts_at(50), None);
    let v = wait_for(&core, &rx, |v| window_loaded(v, "C1"));
    assert_eq!(shown(&v), (26..=75).collect::<Vec<_>>());
    assert!(v.has_newer);
    let calls = calls.lock().unwrap();
    assert_eq!(
        calls[before..],
        [
            format!("C1 - {} true 25", ts_at(50)),
            format!("C1 {} - false 25", ts_at(50))
        ],
        "{calls:?}"
    );
}

/// A newer page is one call; whether more follow is Slack's `has_more`.
#[test]
fn newer_page_more_from_has_more() {
    for (n, more) in [(137, true), (136, false)] {
        let mut f = fake(AuthResult::Ok);
        f.full.insert("C1".into(), history_of(n));
        let calls = f.range_calls.clone();
        let (core, rx) = ready(f);
        jump_to(&core, "C1", &ts_at(10), None);
        let v = wait_for(&core, &rx, |v| window_loaded(v, "C1"));
        assert_eq!(shown(&v), (0..=35).collect::<Vec<_>>());
        assert!(v.has_newer);

        let before = calls.lock().unwrap().len();
        core.send(Command::LoadNewer {
            channel: "C1".into(),
        });
        let v = wait_for(&core, &rx, |v| v.messages.len() > 36);
        assert_eq!(shown(&v), (0..=135).collect::<Vec<_>>());
        assert_eq!(v.has_newer, more, "{n} messages");
        assert_eq!(
            calls.lock().unwrap()[before..],
            [format!("C1 {} - false 100", ts_at(35))]
        );
    }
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
fn after_a_jump_only_mark_as_read_goes_past_the_loaded_end() {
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
    // "Mark as read" means the channel: up to Slack's latest.
    assert_eq!(*writes.lock().unwrap(), [format!("mark C1 {}", ts_at(99))]);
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
    let rows = v.search.as_ref().unwrap().tabs.messages.rows.clone();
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

/// In a window that does not reach the latest message, Up has no newest own message to edit:
/// the one shown is not the newest. It returns once the window reaches the latest.
#[test]
fn no_last_own_in_a_window_that_misses_the_latest() {
    let mut f = fake(AuthResult::Ok);
    f.full.insert(
        "C1".into(),
        (0..300)
            .map(|i| api_msg(&ts_at(i), "U0", &format!("m{i}")))
            .collect(),
    );
    let (core, rx) = ready(f);

    jump_to(&core, "C1", &ts_at(10), None);
    let v = wait_for(&core, &rx, |v| window_loaded(v, "C1"));
    assert!(v.has_newer);
    assert_eq!(v.last_own_ts, None);

    let mut len = v.messages.len();
    for _ in 0..3 {
        core.send(Command::LoadNewer {
            channel: "C1".into(),
        });
        let v = wait_for(&core, &rx, |v| v.messages.len() > len || !v.has_newer);
        len = v.messages.len();
        if !v.has_newer {
            assert_eq!(v.last_own_ts, Some(ts_at(299)));
            return;
        }
        assert_eq!(v.last_own_ts, None);
    }
    panic!("never reached the latest");
}

/// `+:emoji:` after a jump into history: the conversation's latest, never the newest shown.
#[test]
fn a_reaction_in_a_jumped_window_goes_to_slacks_latest() {
    let mut f = fake(AuthResult::Ok);
    f.full.insert("C1".into(), history_of(100));
    f.counts = Counts {
        channels: vec![ConversationCounts {
            id: "C1".into(),
            has_unreads: false,
            mention_count: 0,
            latest: Some(ts_at(99)),
            last_read: Some(ts_at(99)),
        }],
        mpims: vec![],
        ims: vec![],
        threads: Default::default(),
    };
    let writes = writes_of(&f);
    let (core, rx) = ready(f);
    jump_to(&core, "C1", &ts_at(50), None);
    let v = wait_for(&core, &rx, |v| window_loaded(v, "C1"));
    assert!(v.has_newer);
    let latest = PlusTarget::Message {
        channel: "C1".into(),
        ts: ts_at(99),
        already: false,
    };
    assert_eq!(plus_target(&v, false, "tada"), latest);

    // The message is not loaded: the reaction still goes out.
    core.send(Command::AddReaction("C1".into(), ts_at(99), "tada".into()));
    let deadline = Instant::now() + Duration::from_secs(10);
    while writes.lock().unwrap().is_empty() {
        assert!(Instant::now() < deadline, "no reaction was sent");
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(
        *writes.lock().unwrap(),
        [format!("react C1 {} tada", ts_at(99))]
    );
}

#[test]
fn a_reaction_with_the_latest_unknown_has_no_target() {
    let mut f = fake(AuthResult::Ok);
    f.full.insert("C1".into(), history_of(100));
    let (core, rx) = ready(f);
    jump_to(&core, "C1", &ts_at(50), None);
    let v = wait_for(&core, &rx, |v| window_loaded(v, "C1"));
    assert!(v.has_newer);
    assert_eq!(plus_target(&v, false, "tada"), PlusTarget::Unknown);
}

#[test]
fn a_thread_still_loading_has_no_reaction_target() {
    let store = cached_store();
    let mut reply = cached_msg("C1", &ts_at(51), "old reply");
    reply.thread_ts = Some(ts_at(50));
    let mut root = cached_msg("C1", &ts_at(50), "root");
    root.thread_ts = Some(ts_at(50));
    store.put_messages("C1", &[root, reply]).unwrap();
    let mut f = threaded_fake(true);
    let gate = Arc::new(Semaphore::new(0));
    f.replies_gate = Some(gate.clone());
    let (core, rx) = start(store, f);
    wait_for(&core, &rx, |v| v.status == Status::Ready);
    core.send(Command::OpenThread {
        channel: "C1".into(),
        ts: ts_at(50),
    });
    let v = wait_for(&core, &rx, |v| {
        v.thread.as_ref().is_some_and(|t| t.rows.len() == 2)
    });
    assert_eq!(plus_target(&v, true, "tada"), PlusTarget::Unknown);
    gate.add_permits(1);
    let loaded = |v: &ViewState| {
        let target = plus_target(v, true, "tada");
        matches!(target, PlusTarget::Message { ts, .. } if ts == REPLY_TS)
    };
    wait_for(&core, &rx, loaded);
}

/// Yours is stored under another name of the same emoji: it says already reacted.
#[test]
fn an_alias_of_your_reaction_counts_as_already_reacted() {
    let mut f = fake(AuthResult::Ok);
    let mut all = history_of(3);
    all[2].reactions = vec![slack_api::Reaction {
        name: "thumbsup".into(),
        users: vec!["U0".into()],
        count: 1,
    }];
    f.history.insert(
        "C1".into(),
        HistoryPage {
            messages: all,
            has_more: false,
            next_cursor: None,
        },
    );
    let (core, rx) = ready(f);
    core.send(Command::OpenChannel("C1".into()));
    let v = wait_for(&core, &rx, |v| {
        window_loaded(v, "C1") && v.messages.len() == 3
    });
    let target = plus_target(&v, false, "+1");
    assert!(
        matches!(target, PlusTarget::Message { already: true, .. }),
        "{target:?}"
    );
}
