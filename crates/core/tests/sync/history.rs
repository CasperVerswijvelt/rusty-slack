//! History paging, unread divider and threads.

use crate::sync_support::*;
use slack_api::ConversationKind as ApiKind;
use slack_core::*;
use slack_store::{ConversationKind, ConversationRecord, MessageRecord, Store, WorkspaceRecord};
use std::sync::Arc;
use tokio::sync::Semaphore;

/// C1 with four messages, of which the latest page holds the newest two.
fn paged_fake() -> Fake {
    let mut f = fake(AuthResult::Ok);
    f.history.insert(
        "C1".into(),
        page(
            &[
                ("1700000200.000100", "U1", "three"),
                ("1700000300.000100", "U2", "four"),
            ],
            true,
        ),
    );
    f.older.insert(
        ("C1".into(), "1700000200.000100".into()),
        page(
            &[
                ("1700000000.000100", "U1", "one"),
                ("1700000100.000100", "U2", "two"),
            ],
            false,
        ),
    );
    f
}

#[test]
fn older_page_prepends_and_tracks_has_older() {
    let (core, rx) = start(Store::open_in_memory().unwrap(), paged_fake());
    wait_for(&core, &rx, |v| v.status == Status::Ready);
    let v = open(&core, &rx, "C1", 2);
    assert!(v.has_older);

    core.send(Command::LoadOlder);
    let v = wait_for(&core, &rx, |v| v.messages.len() == 4);
    assert_eq!(texts(&v), ["one", "two", "three", "four"]);
    assert!(!v.has_older);
}

#[test]
fn load_older_without_more_is_noop() {
    let mut f = fake(AuthResult::Ok);
    f.history.insert(
        "C1".into(),
        page(&[("1700000200.000100", "U1", "only")], false),
    );
    let calls = f.older_calls.clone();
    let (core, rx) = start(Store::open_in_memory().unwrap(), f);
    wait_for(&core, &rx, |v| v.status == Status::Ready);
    core.send(Command::OpenChannel("C1".into()));
    let v = wait_for(&core, &rx, |v| {
        v.selected.as_deref() == Some("C1") && !v.messages.is_empty() && !v.has_older
    });
    assert_eq!(texts(&v), ["only"]);

    core.send(Command::LoadOlder);
    // Commands run in order: once C2 shows, LoadOlder was handled.
    core.send(Command::OpenChannel("C2".into()));
    wait_for(&core, &rx, |v| v.selected.as_deref() == Some("C2"));
    assert!(calls.lock().unwrap().is_empty());
}

#[test]
fn back_to_back_load_older_fetches_one_page() {
    let f = paged_fake();
    let calls = f.older_calls.clone();
    let (core, rx) = start(Store::open_in_memory().unwrap(), f);
    wait_for(&core, &rx, |v| v.status == Status::Ready);
    open(&core, &rx, "C1", 2);

    core.send(Command::LoadOlder);
    core.send(Command::LoadOlder);
    // Commands run in order: once C2 shows, both LoadOlder were handled.
    core.send(Command::OpenChannel("C2".into()));
    wait_for(&core, &rx, |v| v.selected.as_deref() == Some("C2"));
    assert_eq!(calls.lock().unwrap().len(), 1);
}

#[test]
fn a_failed_older_page_can_be_asked_again() {
    let mut f = paged_fake();
    f.range_errors.insert("C1".into());
    let (core, rx) = start(Store::open_in_memory().unwrap(), f);
    wait_for(&core, &rx, |v| v.status == Status::Ready);
    open(&core, &rx, "C1", 2);

    core.send(Command::LoadOlder);
    let v = wait_for(&core, &rx, |v| v.older.answered == 1);
    assert!(v.older.failed && !v.has_older);
    core.send(Command::LoadOlder);
    wait_for(&core, &rx, |v| v.older.answered == 2);
}

#[test]
fn refetch_latest_keeps_older_pages() {
    let f = paged_fake();
    let history_now = f.history_now.clone();
    let calls = f.older_calls.clone();
    let (core, rx) = start(Store::open_in_memory().unwrap(), f);
    wait_for(&core, &rx, |v| v.status == Status::Ready);
    open(&core, &rx, "C1", 2);
    core.send(Command::LoadOlder);
    wait_for(&core, &rx, |v| v.messages.len() == 4);

    // The refetched latest page overlaps what is shown and brings one new message.
    history_now.lock().unwrap().insert(
        "C1".into(),
        page(
            &[
                ("1700000200.000100", "U1", "three"),
                ("1700000300.000100", "U2", "four"),
                ("1700000400.000100", "U2", "five"),
            ],
            true,
        ),
    );
    core.send(Command::Refresh);
    let v = wait_for(&core, &rx, |v| v.messages.len() == 5);
    assert_eq!(texts(&v), ["one", "two", "three", "four", "five"]);
    assert!(!v.has_older, "the start of the history stays known");
    core.send(Command::LoadOlder);
    core.send(Command::OpenChannel("C2".into()));
    wait_for(&core, &rx, |v| v.selected.as_deref() == Some("C2"));
    assert_eq!(calls.lock().unwrap().len(), 1);
}

#[test]
fn leaving_drops_the_far_scrollback_and_the_cache_gives_it_back() {
    let store = Store::open_in_memory().unwrap();
    let msgs: Vec<_> = (0..250)
        .map(|i| cached_msg("C1", &format!("{}.000100", 1_700_000_000 + i), "old"))
        .collect();
    store.put_messages("C1", &msgs).unwrap();
    let mut f = fake(AuthResult::Ok);
    // Slack answers neither the latest page nor an older one: the rows come from the cache.
    f.history_gate = Some(Arc::new(Semaphore::new(0)));
    f.range_errors.insert("C1".into());
    let (core, rx) = start(store, f);
    wait_for(&core, &rx, |v| v.status == Status::Ready);
    open(&core, &rx, "C1", 100);
    core.send(Command::LoadOlder);
    wait_for(&core, &rx, |v| v.messages.len() == 200);

    core.send(Command::OpenChannel("C2".into()));
    wait_for(&core, &rx, |v| v.selected.as_deref() == Some("C2"));
    let v = open(&core, &rx, "C1", 100);
    assert!(v.has_older);
    core.send(Command::LoadOlder);
    wait_for(&core, &rx, |v| v.messages.len() == 200);
}

fn divider_at(v: &ViewState) -> Option<usize> {
    v.messages.iter().position(|r| r.new_divider)
}

#[test]
fn new_divider_stays_fixed_while_cursor_advances() {
    let f = unread_fake("1700000100.000100");
    let counts_now = f.counts_now.clone();
    let (core, rx) = start(Store::open_in_memory().unwrap(), f);
    wait_for(&core, &rx, |v| v.status == Status::Ready);
    let v = open(&core, &rx, "C1", 3);
    assert_eq!(divider_at(&v), Some(1));

    *counts_now.lock().unwrap() = Some(counts_for("C1", Some("1700000300.000100")));
    core.send(Command::Refresh);
    let v = wait_for(&core, &rx, |v| {
        v.sections[0].rows.iter().any(|r| r.id == "C1" && !r.unread)
    });
    assert_eq!(divider_at(&v), Some(1));
}

#[test]
fn new_divider_gone_after_reopen_when_caught_up() {
    let f = unread_fake("1700000100.000100");
    let counts_now = f.counts_now.clone();
    let (core, rx) = start(Store::open_in_memory().unwrap(), f);
    wait_for(&core, &rx, |v| v.status == Status::Ready);
    let v = open(&core, &rx, "C1", 3);
    assert_eq!(divider_at(&v), Some(1));

    core.send(Command::OpenChannel("C2".into()));
    wait_for(&core, &rx, |v| v.selected.as_deref() == Some("C2"));
    *counts_now.lock().unwrap() = Some(counts_for("C1", Some("1700000300.000100")));
    core.send(Command::Refresh);
    wait_for(&core, &rx, |v| {
        v.sections[0].rows.iter().any(|r| r.id == "C1" && !r.unread)
    });
    let v = open(&core, &rx, "C1", 3);
    assert_eq!(divider_at(&v), None);
}

#[test]
fn last_read_kept_when_counts_lack_it() {
    let (_tmp, store, path) = file_store();
    let c1 = ConversationRecord {
        id: "C1".into(),
        name: "general".into(),
        kind: ConversationKind::Channel,
        is_private: false,
        unread: true,
        mentions: 0,
        latest_ts: None,
        dm_peer: None,
        mpim_members: vec![],
        last_read: Some("1700000100.000100".into()),
    };
    store.put_conversations(std::slice::from_ref(&c1)).unwrap();
    let mut f = unread_fake("1700000100.000100");
    // Counts know C1 but give no cursor; boot gives none either.
    f.counts = counts_for("C1", None);
    // C2's cursor comes from boot.
    f.boot.channels[1].last_read = Some("1700000050.000100".into());
    let (core, rx) = start(store, f);
    wait_for(&core, &rx, |v| v.status == Status::Ready);
    let v = open(&core, &rx, "C1", 3);
    assert_eq!(divider_at(&v), Some(1));

    let convs = Store::open(&path).unwrap().conversations().unwrap();
    let last_read = |id: &str| {
        convs
            .iter()
            .find(|c| c.id == id)
            .and_then(|c| c.last_read.clone())
    };
    assert_eq!(last_read("C1"), c1.last_read);
    assert_eq!(last_read("C2").as_deref(), Some("1700000050.000100"));
    drop(core);
}

#[test]
fn counts_cursor_wins_over_boot() {
    let mut f = unread_fake("1700000100.000100");
    f.boot.channels[0].last_read = Some("1700000300.000100".into());
    let (core, rx) = start(Store::open_in_memory().unwrap(), f);
    wait_for(&core, &rx, |v| v.status == Status::Ready);
    let v = open(&core, &rx, "C1", 3);
    assert_eq!(divider_at(&v), Some(1));
}

#[test]
fn placeholder_names_channel_or_person() {
    let mut f = fake(AuthResult::Ok);
    f.history.insert(
        "D1".into(),
        page(&[("1700000100.000100", "U1", "hi")], false),
    );
    let (core, rx) = start(Store::open_in_memory().unwrap(), f);
    let v = wait_for(&core, &rx, |v| v.status == Status::Ready);
    assert_eq!(v.composer_placeholder, "");
    core.send(Command::OpenChannel("C1".into()));
    let v = wait_for(&core, &rx, |v| v.selected.as_deref() == Some("C1"));
    assert_eq!(v.composer_placeholder, "Message #general");
    let v = open(&core, &rx, "D1", 1);
    assert_eq!(v.composer_placeholder, "Message Peer U1");
}

#[test]
fn self_id_loaded_from_cache_and_auth_test() {
    let store = cached_store();
    store
        .put_workspace(&WorkspaceRecord {
            team_id: "T1".into(),
            team_name: "Acme cached".into(),
            team_url: "https://acme.slack.com/".into(),
            self_user_id: "UC".into(),
            icon_url: None,
        })
        .unwrap();
    store
        .put_messages(
            "C1",
            &[
                MessageRecord {
                    user: Some("UC".into()),
                    ..cached_msg("C1", "1700000000.000100", "cached self")
                },
                MessageRecord {
                    user: Some("U0".into()),
                    ..cached_msg("C1", "1700000060.000100", "auth self")
                },
            ],
        )
        .unwrap();
    let auth_gate = Arc::new(Semaphore::new(0));
    let history_gate = Arc::new(Semaphore::new(0));
    let mut f = fake(AuthResult::Ok);
    f.auth_gate = Some(auth_gate.clone());
    f.history_gate = Some(history_gate);
    let (core, rx) = start(store, f);
    let v = open(&core, &rx, "C1", 2);
    let own: Vec<_> = v.messages.iter().map(|r| r.is_own).collect();
    assert_eq!(own, [true, false]);
    assert_eq!(v.last_own_ts.as_deref(), Some("1700000000.000100"));

    auth_gate.add_permits(1);
    let v = wait_for(&core, &rx, |v| v.messages.get(1).is_some_and(|r| r.is_own));
    assert!(!v.messages[0].is_own);
    assert_eq!(v.last_own_ts.as_deref(), Some("1700000060.000100"));
}

fn thread_texts(v: &ViewState) -> Vec<String> {
    let t = v.thread.as_ref().expect("a thread view");
    t.rows
        .iter()
        .flat_map(|r| &r.spans)
        .map(|s| match s {
            Span::Text { text, .. } => text.clone(),
            other => format!("{other:?}"),
        })
        .collect()
}

const ROOT: &str = "1700000100.000100";

#[test]
fn open_thread_fetches_replies_and_publishes_thread_view() {
    let store = cached_store();
    store
        .put_messages(
            "C1",
            &[
                MessageRecord {
                    thread_ts: Some(ROOT.into()),
                    reply_count: 1,
                    ..cached_msg("C1", ROOT, "parent")
                },
                MessageRecord {
                    thread_ts: Some(ROOT.into()),
                    ..cached_msg("C1", "1700000110.000100", "stale")
                },
            ],
        )
        .unwrap();
    let gate = Arc::new(Semaphore::new(0));
    let mut f = fake(AuthResult::Ok);
    f.replies_gate = Some(gate.clone());
    f.threads.insert(
        ROOT.into(),
        vec![thread_page(
            ROOT,
            &[
                ("1700000120.000100", "U2", "one"),
                ("1700000130.000100", "U9", "two"),
            ],
            None,
        )],
    );
    f.users.insert("U9".into(), user("U9", "Nine"));
    let (core, rx) = start(store, f);
    wait_for(&core, &rx, |v| v.status == Status::Ready);
    core.send(Command::OpenThread {
        channel: "C1".into(),
        ts: ROOT.into(),
    });
    // The cache first.
    let v = wait_for(&core, &rx, |v| v.thread.is_some());
    assert_eq!(thread_texts(&v), ["parent", "stale"]);
    let t = v.thread.as_ref().unwrap();
    assert_eq!((t.channel.as_str(), t.root_ts.as_str()), ("C1", ROOT));
    assert_eq!(t.title, "#general");

    gate.add_permits(1);
    let v = wait_for(&core, &rx, |v| {
        v.thread.as_ref().is_some_and(|t| t.rows.len() == 3)
    });
    assert_eq!(thread_texts(&v), ["parent", "one", "two"]);
    let authors: Vec<_> = v
        .thread
        .as_ref()
        .unwrap()
        .rows
        .iter()
        .map(|r| r.author.clone())
        .collect();
    assert_eq!(authors[2], "Nine", "unknown reply authors are fetched");

    core.send(Command::CloseThread);
    wait_for(&core, &rx, |v| v.thread.is_none());

    // Stored with `replace_thread`: the next open shows the fetched replies from the cache.
    core.send(Command::OpenThread {
        channel: "C1".into(),
        ts: ROOT.into(),
    });
    let v = wait_for(&core, &rx, |v| v.thread.is_some());
    assert_eq!(thread_texts(&v), ["parent", "one", "two"]);
}

/// Slack's pages of a 6-reply thread at limit 2: parent plus the newest 2 replies, then the
/// cursor goes older; the parent repeats on every page.
fn six_reply_fake() -> Fake {
    let mut f = fake(AuthResult::Ok);
    let r = |i: u32| (format!("17000001{i}0.000100"), format!("r{i}"));
    let page = |a: u32, b: u32, more: Option<&str>| {
        let (ra, rb) = (r(a), r(b));
        thread_page(ROOT, &[(&ra.0, "U2", &ra.1), (&rb.0, "U2", &rb.1)], more)
    };
    f.threads.insert(
        ROOT.into(),
        vec![
            page(5, 6, Some("p1")),
            page(3, 4, Some("p2")),
            page(1, 2, None),
        ],
    );
    f
}

fn open_root(core: &Core) {
    core.send(Command::OpenThread {
        channel: "C1".into(),
        ts: ROOT.into(),
    });
}

#[test]
fn replies_paging_newest_first_cursor_older() {
    let f = six_reply_fake();
    let calls = f.replies_calls.clone();
    let (core, rx) = start(Store::open_in_memory().unwrap(), f);
    wait_for(&core, &rx, |v| v.status == Status::Ready);
    open_root(&core);
    let v = wait_for(&core, &rx, |v| {
        v.thread.as_ref().is_some_and(|t| t.rows.len() == 7)
    });
    assert_eq!(
        thread_texts(&v),
        ["parent", "r1", "r2", "r3", "r4", "r5", "r6"]
    );
    assert_eq!(
        *calls.lock().unwrap(),
        [
            format!("C1 {ROOT} -"),
            format!("C1 {ROOT} p1"),
            format!("C1 {ROOT} p2")
        ]
    );
}

#[test]
fn replies_parent_repeated_per_page_kept_once() {
    let store = Store::open_in_memory().unwrap();
    let (core, rx) = start(store, six_reply_fake());
    wait_for(&core, &rx, |v| v.status == Status::Ready);
    open_root(&core);
    let v = wait_for(&core, &rx, |v| {
        v.thread.as_ref().is_some_and(|t| t.rows.len() > 1)
    });
    let rows = &v.thread.as_ref().unwrap().rows;
    assert_eq!(rows.iter().filter(|r| r.ts == ROOT).count(), 1);
    assert_eq!(rows.len(), 7);
    // The cache holds it once too: the next open shows the same rows before any fetch.
    core.send(Command::CloseThread);
    wait_for(&core, &rx, |v| v.thread.is_none());
    open_root(&core);
    let v = wait_for(&core, &rx, |v| v.thread.is_some());
    assert_eq!(
        thread_texts(&v),
        ["parent", "r1", "r2", "r3", "r4", "r5", "r6"]
    );
}

#[test]
fn thread_pages_until_done_capped_at_1000() {
    let mut f = fake(AuthResult::Ok);
    f.threads.insert(
        ROOT.into(),
        vec![
            thread_page(ROOT, &[("1700000130.000100", "U2", "two")], Some("p1")),
            thread_page(ROOT, &[("1700000120.000100", "U2", "one")], None),
        ],
    );
    let calls = f.replies_calls.clone();
    let (core, rx) = start(Store::open_in_memory().unwrap(), f);
    wait_for(&core, &rx, |v| v.status == Status::Ready);
    core.send(Command::OpenThread {
        channel: "C1".into(),
        ts: ROOT.into(),
    });
    let v = wait_for(&core, &rx, |v| {
        v.thread.as_ref().is_some_and(|t| t.rows.len() == 3)
    });
    assert_eq!(thread_texts(&v), ["parent", "one", "two"]);
    assert_eq!(
        *calls.lock().unwrap(),
        [format!("C1 {ROOT} -"), format!("C1 {ROOT} p1")]
    );

    let mut f = fake(AuthResult::Ok);
    f.endless_threads = true;
    let calls = f.replies_calls.clone();
    let (core, rx) = start(Store::open_in_memory().unwrap(), f);
    wait_for(&core, &rx, |v| v.status == Status::Ready);
    core.send(Command::OpenThread {
        channel: "C1".into(),
        ts: ROOT.into(),
    });
    let v = wait_for(&core, &rx, |v| {
        v.thread.as_ref().is_some_and(|t| t.rows.len() > 1)
    });
    let rows = &v.thread.as_ref().unwrap().rows;
    assert_eq!(rows.len(), 1001, "the parent and the newest 1000 replies");
    let base = 1_700_000_100;
    let oldest_kept = base + ENDLESS_NEWEST - 999;
    assert_eq!(rows[1].ts, format!("{oldest_kept}.000100"));
    assert_eq!(rows[1000].ts, format!("{}.000100", base + ENDLESS_NEWEST));
    let n = calls.lock().unwrap().len();
    assert!((1..=10).contains(&n), "{n} pages");
    // Commands run in order: once C2 shows, no page is still being fetched for the thread.
    core.send(Command::OpenChannel("C2".into()));
    wait_for(&core, &rx, |v| v.selected.as_deref() == Some("C2"));
    assert_eq!(calls.lock().unwrap().len(), n, "paging stopped at the cap");
}

#[test]
fn thread_rows_group_like_channel_rows() {
    let mut f = fake(AuthResult::Ok);
    let mut page = thread_page(
        ROOT,
        &[
            ("1700000120.000100", "U2", "a"),
            ("1700000150.000100", "U2", "b"),
            ("1700000200.000100", "U0", "mine"),
            ("1700000900.000100", "U0", "later"),
        ],
        None,
    );
    page.messages[1].reactions = vec![slack_api::Reaction {
        name: "+1".into(),
        count: 2,
        users: vec!["U2".into(), "U0".into()],
    }];
    page.messages[4].subtype = Some("thread_broadcast".into());
    f.threads.insert(ROOT.into(), vec![page]);
    let (core, rx) = start(Store::open_in_memory().unwrap(), f);
    wait_for(&core, &rx, |v| v.status == Status::Ready);
    core.send(Command::OpenThread {
        channel: "C1".into(),
        ts: ROOT.into(),
    });
    let v = wait_for(&core, &rx, |v| {
        v.thread.as_ref().is_some_and(|t| t.rows.len() == 5)
    });
    let t = v.thread.as_ref().unwrap();
    let headers: Vec<_> = t.rows.iter().map(|r| r.show_header).collect();
    assert_eq!(headers, [true, true, false, true, true]);
    let own: Vec<_> = t.rows.iter().map(|r| r.is_own).collect();
    assert_eq!(own, [false, false, false, true, true]);
    assert!(t.rows[1].reactions[0].mine);
    assert!(t.rows[4].broadcast);
    assert!(t.rows.iter().all(|r| !r.new_divider));
    assert_eq!(t.last_own_ts.as_deref(), Some("1700000900.000100"));
}

#[test]
fn broadcast_label_for_channel_and_dm() {
    let mut f = fake(AuthResult::Ok);
    let mut group = api_conv("G1", "mpdm-me--u1--u2-1", ApiKind::Mpim, None);
    group.members = vec!["U0".into(), "U1".into(), "U2".into()];
    f.boot.is_open.push("G1".into());
    f.boot.mpims.push(group);
    let (core, rx) = start(Store::open_in_memory().unwrap(), f);
    wait_for(&core, &rx, |v| v.status == Status::Ready && named(v));
    let mut seen = Vec::new();
    for ch in ["C1", "D1", "G1"] {
        core.send(Command::OpenThread {
            channel: ch.into(),
            ts: ROOT.into(),
        });
        let v = wait_for(&core, &rx, |v| {
            v.thread.as_ref().is_some_and(|t| t.channel == ch)
        });
        let t = v.thread.as_ref().unwrap();
        seen.push((
            t.title.clone(),
            t.broadcast_label.clone(),
            t.broadcast_target.clone(),
        ));
    }
    assert_eq!(
        seen,
        [
            (
                "#general".to_string(),
                "Also send to ".to_string(),
                Some("#general".to_string())
            ),
            (
                "Peer U1".to_string(),
                "Also send as direct message".to_string(),
                None
            ),
            (
                "Peer U1, Peer U2".to_string(),
                "Also send to the group".to_string(),
                None
            ),
        ]
    );
    // A conversation not in the sidebar opens no thread.
    core.send(Command::OpenThread {
        channel: "C404".into(),
        ts: ROOT.into(),
    });
    // Commands run in order: once C2 shows read, the thread command was handled.
    core.send(Command::MarkRead {
        channel: "C2".into(),
    });
    let v = wait_for(&core, &rx, |v| {
        v.sections[0].rows.iter().any(|r| r.id == "C2" && !r.unread)
    });
    assert_eq!(v.thread.as_ref().map(|t| t.channel.as_str()), Some("G1"));
}

/// The empty text waits for Slack: held, then an answer with nothing in it.
#[test]
fn an_uncached_conversation_is_pending_until_its_history_answers() {
    let gate = Arc::new(Semaphore::new(0));
    let mut f = fake(AuthResult::Ok);
    f.history_gate = Some(gate.clone());
    let asked = f.history_asked.clone();
    let (core, rx) = start(Store::open_in_memory().unwrap(), f);
    wait_for(&core, &rx, |v| v.status == Status::Ready);
    core.send(Command::OpenChannel("C1".into()));
    let v = wait_for(&core, &rx, |v| {
        v.selected.as_deref() == Some("C1") && asked.lock().unwrap().iter().any(|c| c == "C1")
    });
    assert!(v.history_pending && !v.latest_known);

    gate.add_permits(100);
    let v = wait_for(&core, &rx, |v| !v.history_pending);
    assert!(v.latest_known && v.messages.is_empty());
}

/// A failure ends the wait without saying the conversation is empty, and a later sync loads it.
#[test]
fn a_failed_history_ends_the_wait_and_a_refresh_loads_it() {
    let mut f = fake(AuthResult::Ok);
    f.history.insert(
        "C1".into(),
        page(&[("1700000200.000100", "U1", "late")], false),
    );
    let errors = f.write_errors.clone();
    errors.lock().unwrap().insert("history");
    let (core, rx) = start(Store::open_in_memory().unwrap(), f);
    wait_for(&core, &rx, |v| v.status == Status::Ready);
    core.send(Command::OpenChannel("C1".into()));
    let v = wait_for(&core, &rx, |v| {
        v.selected.as_deref() == Some("C1") && matches!(v.status, Status::Error(_))
    });
    assert!(!v.history_pending && !v.latest_known);

    errors.lock().unwrap().clear();
    core.send(Command::Refresh);
    let v = wait_for(&core, &rx, |v| !v.messages.is_empty());
    assert_eq!(texts(&v), ["late"]);
    assert!(v.latest_known && !v.history_pending);
}

#[test]
fn an_offline_start_without_cached_messages_does_not_wait_forever() {
    let f = fake(AuthResult::Unreachable);
    f.write_errors.lock().unwrap().insert("history");
    let (core, rx) = start(cached_store(), f);
    wait_for(&core, &rx, |v| v.status == Status::Offline);
    core.send(Command::OpenChannel("C1".into()));
    core.send(Command::OpenChannel("C1".into()));
    let v = wait_for(&core, &rx, |v| v.selected.as_deref() == Some("C1"));
    assert!(!v.history_pending && !v.latest_known && v.messages.is_empty());
}

/// Before the first sync there is no conversation to list yet, which is not "none".
#[test]
fn dms_and_unreads_load_until_the_first_sync() {
    let gate = Arc::new(Semaphore::new(0));
    let mut f = fake(AuthResult::Ok);
    f.auth_gate = Some(gate.clone());
    let (core, rx) = start(Store::open_in_memory().unwrap(), f);
    let shown = |v: &ViewState, kind| {
        let mut shown = v.view.iter().chain(&v.side);
        shown.find(|d| d.kind == kind).map(|d| d.state.clone())
    };
    for kind in [ViewKind::Dms, ViewKind::Unreads] {
        core.send(Command::OpenView(kind));
        let v = wait_for(&core, &rx, |v| shown(v, kind).is_some());
        assert_eq!(shown(&v, kind), Some(ViewStatus::Loading), "{kind:?}");
    }
    gate.add_permits(1);
    wait_for(&core, &rx, |v| {
        shown(v, ViewKind::Unreads) == Some(ViewStatus::Ready)
    });
}
