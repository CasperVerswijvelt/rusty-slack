//! Search.

use crate::sync_support::*;
use slack_api::User;
use slack_core::*;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};
use tokio::sync::Semaphore;

// Search.

#[test]
fn search_rows_resolve_channel_author_and_highlights() {
    let mut f = fake(AuthResult::Ok);
    f.users.insert(
        "U7".into(),
        User {
            avatar_url: Some("https://avatars.slack-edge.com/zed.png".into()),
            ..user("U7", "Zed")
        },
    );
    let dm = slack_api::SearchMatch {
        files: Vec::new(),
        channel_name: Some("U1".into()),
        is_im: true,
        thread_ts: Some("1699999000.000100".into()),
        ..search_match(
            "D1",
            "1700000100.000200",
            "U1",
            "\u{E000}deploy\u{E001} too",
        )
    };
    let elsewhere = slack_api::SearchMatch {
        files: Vec::new(),
        channel_name: Some("secret".into()),
        ..search_match("C9", "1700000200.000100", "U1", "a \u{E000}deploy\u{E001}")
    };
    let group = slack_api::SearchMatch {
        files: Vec::new(),
        channel_name: Some("mpdm-ann--bob-1".into()),
        is_mpim: true,
        ..search_match("G9", "1700000300.000100", "U2", "\u{E000}deploy\u{E001}")
    };
    let first = search_match(
        "C1",
        "1700000000.000100",
        "U7",
        "Time to \u{E000}deploy\u{E001} *the \u{E000}app\u{E001}*",
    );
    f.search_pages.insert(
        ("deploy".into(), 1),
        search_page(vec![first, dm, elsewhere, group], 4, 1),
    );
    let calls = f.user_calls.clone();
    let (core, rx) = ready(f);

    search(&core, "deploy", 1);
    let v = wait_for(&core, &rx, |v| {
        search_done(v, "deploy") && v.search.as_ref().unwrap().tabs.messages.rows[0].author == "Zed"
    });
    assert!(calls.lock().unwrap().contains(&"U7".to_string()));
    let s = &v.search.as_ref().unwrap().tabs.messages;
    assert_eq!(s.state.status, SearchStatus::Done);
    assert_eq!((s.state.total, s.state.has_more), (Some(4), false));
    let r = &s.rows[0];
    assert_eq!(r.channel_id, "C1");
    assert_eq!(r.channel_label, "#general");
    assert_eq!(
        r.avatar,
        Some(MediaKey("https://avatars.slack-edge.com/zed.png".into()))
    );
    assert_eq!(r.thread_ts, None);
    // 2023-11-14 22:13:20 UTC in Brussels.
    assert_eq!(r.stamp_label, "Nov 14th at 23:13");
    let texts: Vec<_> = r
        .spans
        .iter()
        .map(|s| match &s.span {
            Span::Text { text, style } => (text.as_str(), style.bold, s.highlights.clone()),
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(
        texts,
        vec![
            ("Time to deploy ", false, one(8, 14)),
            ("the app", true, one(4, 7))
        ]
    );
    let r = &s.rows[1];
    assert_eq!(
        (r.channel_label.as_str(), r.author.as_str()),
        ("Peer U1", "Peer U1")
    );
    assert_eq!(r.thread_ts.as_deref(), Some("1699999000.000100"));
    assert_eq!(r.spans[0].highlights, one(0, 6));
    assert_eq!(s.rows[2].channel_label, "#secret");
    assert_eq!(s.rows[3].channel_label, "ann, bob");
}

#[test]
fn newer_search_wins_over_older() {
    let mut f = fake(AuthResult::Ok);
    let gate = Arc::new(Semaphore::new(0));
    f.search_gates.insert("old".into(), gate.clone());
    f.search_pages.insert(
        ("old".into(), 1),
        search_page(vec![search_match("C1", "1.000100", "U1", "old")], 1, 1),
    );
    f.search_pages.insert(
        ("new".into(), 1),
        search_page(vec![search_match("C1", "2.000100", "U1", "new")], 1, 1),
    );
    let done = f.searches_done.clone();
    let (core, rx) = ready(f);

    search(&core, "old", 1);
    search(&core, "new", 1);
    wait_for(&core, &rx, |v| search_done(v, "new"));
    gate.add_permits(1);
    let deadline = Instant::now() + Duration::from_secs(10);
    while done.load(Ordering::SeqCst) < 2 {
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(5));
    }
    // The old answer was handled by now.
    settle_quiet(&core, &rx);
    let v = core.view();
    let s = &v.search.as_ref().unwrap().tabs.messages;
    assert_eq!(v.search.as_ref().unwrap().query, "new");
    assert_eq!(s.rows.len(), 1);
    assert_eq!(s.rows[0].ts, "2.000100");
}

#[test]
fn search_error_is_plain_words() {
    let mut f = fake(AuthResult::Ok);
    f.search_fails = true;
    let (core, rx) = ready(f);
    search(&core, "deploy", 1);
    let v = wait_for(&core, &rx, |v| search_done(v, "deploy"));
    let s = &v.search.as_ref().unwrap().tabs.messages;
    assert_eq!(
        s.state.status,
        SearchStatus::Error("Couldn't search.".into())
    );
    assert!(s.rows.is_empty());
    // A failed search is not a failed workspace.
    assert_eq!(v.status, Status::Ready);
}

#[test]
fn search_pages_append() {
    let mut f = fake(AuthResult::Ok);
    let matches = |from: u32, n: u32| {
        (from..from + n)
            .map(|i| search_match("C1", &format!("{}.000100", 2000 - i), "U1", "x"))
            .collect::<Vec<_>>()
    };
    f.search_pages
        .insert(("x".into(), 1), search_page(matches(0, 20), 25, 1));
    f.search_pages
        .insert(("x".into(), 2), search_page(matches(20, 5), 25, 2));
    let calls = f.search_calls.clone();
    let (core, rx) = ready(f);

    search(&core, "x", 1);
    let v = wait_for(&core, &rx, |v| search_done(v, "x"));
    let s = &v.search.as_ref().unwrap().tabs.messages;
    assert_eq!(
        (s.rows.len(), s.state.total, s.state.has_more),
        (20, Some(25), true)
    );

    search(&core, "x", 2);
    let v = wait_for(&core, &rx, |v| {
        search_done(v, "x") && v.search.as_ref().unwrap().tabs.messages.rows.len() == 25
    });
    let s = &v.search.as_ref().unwrap().tabs.messages;
    assert!(!s.state.has_more);
    let ts: Vec<_> = s.rows.iter().map(|r| r.ts.clone()).collect();
    let want: Vec<_> = (0..25).map(|i| format!("{}.000100", 2000 - i)).collect();
    assert_eq!(ts, want);

    // Nothing more to load: a further page is not asked for.
    search(&core, "x", 3);
    search(&core, "x", 1);
    let deadline = Instant::now() + Duration::from_secs(10);
    while calls.lock().unwrap().len() < 3 {
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(*calls.lock().unwrap(), ["x|1", "x|2", "x|1"]);
}

#[test]
fn failed_search_page_retries() {
    let mut f = fake(AuthResult::Ok);
    let matches = |from: u32, n: u32| {
        (from..from + n)
            .map(|i| search_match("C1", &format!("{}.000100", 2000 - i), "U1", "x"))
            .collect::<Vec<_>>()
    };
    f.search_pages
        .insert(("x".into(), 1), search_page(matches(0, 20), 25, 1));
    f.search_pages
        .insert(("x".into(), 2), search_page(matches(20, 5), 25, 2));
    f.search_fail_once.lock().unwrap().insert("x|2".into());
    let calls = f.search_calls.clone();
    let (core, rx) = ready(f);

    search(&core, "x", 1);
    wait_for(&core, &rx, |v| search_done(v, "x"));
    search(&core, "x", 2);
    let v = wait_for(&core, &rx, |v| {
        v.search
            .as_ref()
            .is_some_and(|s| matches!(s.current().status, SearchStatus::Error(_)))
    });
    let s = &v.search.as_ref().unwrap().tabs.messages;
    assert_eq!((s.rows.len(), s.state.has_more), (20, true));

    // The next page request asks for page 2 again.
    search(&core, "x", 2);
    let v = wait_for(&core, &rx, |v| {
        v.search.as_ref().is_some_and(|s| {
            s.current().status == SearchStatus::Done && s.tabs.messages.rows.len() == 25
        })
    });
    assert!(!v.search.as_ref().unwrap().current().has_more);
    assert_eq!(*calls.lock().unwrap(), ["x|1", "x|2", "x|2"]);
}

#[test]
fn search_from_name_resolves_to_user_id() {
    let f = fake(AuthResult::Ok);
    let calls = f.search_calls.clone();
    let (core, rx) = ready(f);
    wait_for(&core, &rx, named);
    search(&core, "hello from:@u3 in:@u4 -from:@nobody", 1);
    wait_for(&core, &rx, |v| {
        v.search
            .as_ref()
            .is_some_and(|s| s.current().status == SearchStatus::Done)
    });
    assert_eq!(
        *calls.lock().unwrap(),
        ["from:<@U3> in:<@U4> -from:@nobody hello|1"]
    );
}

#[test]
fn close_search_clears_view() {
    let mut f = fake(AuthResult::Ok);
    let gate = Arc::new(Semaphore::new(0));
    f.search_gates.insert("late".into(), gate.clone());
    let done = f.searches_done.clone();
    let (core, rx) = ready(f);

    search(&core, "late", 1);
    wait_for(&core, &rx, |v| v.search.is_some());
    core.send(Command::CloseSearch);
    wait_for(&core, &rx, |v| v.search.is_none());
    gate.add_permits(1);
    let deadline = Instant::now() + Duration::from_secs(10);
    while done.load(Ordering::SeqCst) < 1 {
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(5));
    }
    // The late answer was handled before the next command.
    settle(&core, &rx);
    assert!(core.view().search.is_none());
}

#[test]
fn open_channel_closes_search() {
    let (core, rx) = ready(fake(AuthResult::Ok));
    search(&core, "hello", 1);
    wait_for(&core, &rx, |v| search_done(v, "hello"));
    core.send(Command::OpenChannel("C1".into()));
    wait_for(&core, &rx, |v| v.search.is_none());
}

#[test]
fn searches_are_kept_newest_first_without_blanks_or_later_pages() {
    let (core, rx) = ready(fake(AuthResult::Ok));
    for q in ["alpha", "beta", "  ", "alpha"] {
        search(&core, q, 1);
    }
    search(&core, "beta", 2);
    let v = wait_for(&core, &rx, |v| v.searches == ["alpha", "beta"]);
    assert_eq!(v.searches, ["alpha", "beta"]);
}
