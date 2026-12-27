//! Sync start, cache and error paths against a fake source.

use crate::sync_support::*;
use slack_api::HistoryPage;
use slack_core::*;
use slack_store::{ConversationKind, ConversationRecord, MessageRecord, Store, UserRecord};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use tokio::sync::Semaphore;

#[test]
fn start_publishes_cache_then_network() {
    let gate = Arc::new(Semaphore::new(0));
    let mut f = fake(AuthResult::Ok);
    f.auth_gate = Some(gate.clone());
    let calls = f.user_calls.clone();
    let max = f.max_in_flight.clone();
    let (core, rx) = start(cached_store(), f);

    let first = core.view();
    assert_eq!(first.status, Status::Loading);
    assert_eq!(first.workspace_name, "Acme cached");
    assert_eq!(row_names(&first, 0), ["general"]);

    gate.add_permits(1);
    let v = wait_for(&core, &rx, |v| v.status == Status::Ready && named(v));
    assert_eq!(v.workspace_name, "Acme");
    assert_eq!(row_names(&v, 0), ["general", "news"]);
    let news = &v.sections[0].rows[1];
    assert!(news.unread);
    assert_eq!(news.mentions, 2);
    let mut dms = row_names(&v, 1);
    dms.sort();
    assert_eq!(
        dms,
        [
            "Peer U1", "Peer U2", "Peer U3", "Peer U4", "Peer U5", "Peer U6"
        ]
    );
    assert_eq!(calls.lock().unwrap().len(), 6);
    let max = max.load(Ordering::SeqCst);
    assert!((2..=4).contains(&max), "max in flight {max}");
}

#[test]
fn workspace_icon_url_reaches_view() {
    let url = "https://avatars.slack-edge.com/team_132.png";
    let mut f = fake(AuthResult::Ok);
    f.boot.team.icon = Some(url.into());
    let (core, _rx) = ready(f);
    assert_eq!(core.view().workspace_icon, Some(MediaKey(url.into())));
}

/// Slack's `is_general` flag picks #general (which cannot be left), whatever its name; without
/// the flag the name decides.
#[test]
fn general_channel_from_flag_not_name() {
    let can_leave = |v: &ViewState, id: &str| {
        v.sections
            .iter()
            .flat_map(|s| &s.rows)
            .find(|r| r.id == id)
            .unwrap()
            .can_leave()
    };
    let mut f = fake(AuthResult::Ok);
    f.boot.channels[0].is_general = Some(false);
    f.boot.channels[1].is_general = Some(true);
    let (core, _rx) = ready(f);
    let v = core.view();
    assert!(can_leave(&v, "C1"), "named general, not flagged");
    assert!(!can_leave(&v, "C2"), "flagged general");

    let (core, _rx) = ready(fake(AuthResult::Ok));
    let v = core.view();
    assert!(!can_leave(&v, "C1"), "no flag: the name decides");
    assert!(can_leave(&v, "C2"));
}

/// The cached mute list shows before the first sync answers.
#[test]
fn cached_mute_shows_before_sync() {
    let gate = Arc::new(Semaphore::new(0));
    let mut f = fake(AuthResult::Ok);
    f.auth_gate = Some(gate.clone());
    let store = cached_store();
    store.replace_muted(&["C1".to_string()]).unwrap();
    let (core, _rx) = start(store, f);

    let v = core.view();
    assert_eq!(v.status, Status::Loading);
    assert!(v.sections[0].rows[0].muted);
    gate.add_permits(1);
}

#[test]
fn invalid_auth_sets_signed_out() {
    let (core, rx) = start(cached_store(), fake(AuthResult::Revoked));
    let v = wait_for(&core, &rx, |v| v.status != Status::Loading);
    assert_eq!(v.status, Status::SignedOut { by_user: false });
}

#[test]
fn network_error_with_cache_sets_offline() {
    let (core, rx) = start(cached_store(), fake(AuthResult::Unreachable));
    let v = wait_for(&core, &rx, |v| v.status != Status::Loading);
    assert_eq!(v.status, Status::Offline);
    assert_eq!(row_names(&v, 0), ["general"]);

    let (core, rx) = start(
        Store::open_in_memory().unwrap(),
        fake(AuthResult::Unreachable),
    );
    let v = wait_for(&core, &rx, |v| v.status != Status::Loading);
    assert!(
        matches!(&v.status, Status::Error(m) if m == "Can't reach Slack."),
        "{v:?}"
    );
}

/// A rate limit the client did not retry (its wait was beyond the cap) is handled like any
/// other: the cache shows offline, or a plain error when nothing is cached. No crash.
#[test]
fn rate_limit_without_retry_sets_offline_or_a_plain_error() {
    let (core, rx) = start(cached_store(), fake(AuthResult::Limited));
    let v = wait_for(&core, &rx, |v| v.status != Status::Loading);
    assert_eq!(v.status, Status::Offline);
    assert_eq!(row_names(&v, 0), ["general"]);

    let (core, rx) = start(Store::open_in_memory().unwrap(), fake(AuthResult::Limited));
    let v = wait_for(&core, &rx, |v| v.status != Status::Loading);
    assert_eq!(
        v.status,
        Status::Error("Slack is rate limiting requests. Try again in a minute.".into())
    );
}

#[test]
fn open_channel_shows_cache_then_fetched() {
    let store = cached_store();
    let cached = |ts: &str, text: &str| MessageRecord {
        root: None,
        channel: "C1".into(),
        ts: ts.into(),
        user: Some("U1".into()),
        text: text.into(),
        edited: false,
        reply_count: 0,
        subtype: None,
        author_name: None,
        bot_id: None,
        app_id: None,
        bot: None,
        thread_ts: None,
        latest_reply: None,
        reply_users: Vec::new(),
        reactions: vec![],
        files: vec![],
        files_deleted: false,
        attachments: Vec::new(),
        blocks: Vec::new(),
        pinned_to: Vec::new(),
        rich_text: Vec::new(),
    };
    store
        .put_messages(
            "C1",
            &[
                cached("1700000000.000100", "old one"),
                cached("1700000060.000100", "old two"),
            ],
        )
        .unwrap();
    let gate = Arc::new(Semaphore::new(0));
    let mut f = fake(AuthResult::Ok);
    f.history_gate = Some(gate.clone());
    f.users.insert("U9".into(), user("U9", "Newcomer"));
    f.history.insert(
        "C1".into(),
        HistoryPage {
            // Newest first, as Slack returns them.
            messages: vec![
                api_msg("1700000120.000100", "U9", "fresh"),
                api_msg("1700000060.000100", "U1", "old two"),
                api_msg("1700000000.000100", "U1", "old one"),
            ],
            has_more: false,
            next_cursor: None,
        },
    );
    let calls = f.user_calls.clone();
    let (core, rx) = start(store, f);
    wait_for(&core, &rx, |v| v.status == Status::Ready && named(v));

    core.send(Command::OpenChannel("C1".into()));
    let v = wait_for(&core, &rx, |v| v.selected.as_deref() == Some("C1"));
    assert_eq!(v.channel_title, "#general");
    assert_eq!(v.messages.len(), 2);
    assert_eq!(v.messages[0].author, "Peer U1");

    gate.add_permits(1);
    let v = wait_for(&core, &rx, |v| v.messages.len() == 3);
    assert_eq!(v.messages[2].author, "Newcomer");
    assert_eq!(
        v.messages[2].spans,
        [Span::Text {
            text: "fresh".into(),
            style: TextStyle::default()
        }]
    );
    let calls = calls.lock().unwrap();
    assert_eq!(calls.iter().filter(|c| *c == "U9").count(), 1);
}

/// #2: a cached user shows from cache at once, is refetched once per run in the background,
/// and a later need in the same run makes no call.
#[test]
fn cached_user_refetched_once_per_run() {
    let store = cached_store();
    store
        .put_conversations(&[ConversationRecord {
            id: "D1".into(),
            name: String::new(),
            kind: ConversationKind::Im,
            is_private: true,
            unread: false,
            mentions: 0,
            latest_ts: None,
            dm_peer: Some("U1".into()),
            mpim_members: vec![],
            last_read: None,
        }])
        .unwrap();
    let cached = |id: &str| UserRecord {
        id: id.into(),
        name: id.to_lowercase(),
        real_name: String::new(),
        display_name: format!("Old {id}"),
        avatar_url: None,
        is_bot: false,
        deleted: false,
        ..Default::default()
    };
    store.put_users(&[cached("U1"), cached("U7")]).unwrap();
    store
        .put_messages("C1", &[cached_msg("C1", "1700000000.000100", "hello")])
        .unwrap();
    let gate = Arc::new(Semaphore::new(0));
    let mut f = fake(AuthResult::Ok);
    f.auth_gate = Some(gate.clone());
    f.users.insert("U1".into(), user("U1", "New U1"));
    f.users.insert("U7".into(), user("U7", "New U7"));
    let calls = f.user_calls.clone();
    let history_now = f.history_now.clone();
    let counts_now = f.counts_now.clone();
    // Slack still has C1's message: the open's fetch keeps it, so the view settles on it
    // instead of passing through it.
    history_now.lock().unwrap().insert(
        "C1".into(),
        HistoryPage {
            messages: vec![api_msg("1700000000.000100", "U1", "hello")],
            has_more: false,
            next_cursor: None,
        },
    );
    let (core, rx) = start(store, f);

    let dm = |v: &ViewState| v.sections[1].rows.iter().find(|r| r.id == "D1").cloned();
    let first = core.view();
    assert_eq!(first.status, Status::Loading);
    assert_eq!(dm(&first).unwrap().name, "Old U1");

    gate.add_permits(1);
    wait_for(&core, &rx, |v| {
        v.status == Status::Ready && dm(v).is_some_and(|r| r.name == "New U1")
    });
    let v = open(&core, &rx, "C1", 1);
    assert_eq!(v.messages[0].author, "New U1");
    // A refresh needs U1 again (the DM peer); its sidebar publish, with C2 now read, comes
    // after that need.
    *counts_now.lock().unwrap() = Some(counts_for("C2", Some("1700000300.000100")));
    gate.add_permits(10);
    core.send(Command::Refresh);
    wait_for(&core, &rx, |v| {
        v.sections[0].rows.iter().any(|r| r.id == "C2" && !r.unread)
    });
    // Then cached U7 is needed. The background queue runs in order, so once U7's new name
    // shows, a second U1 call would have been made.
    history_now.lock().unwrap().insert(
        "C2".into(),
        HistoryPage {
            messages: vec![api_msg("1700000000.000200", "U7", "hi")],
            has_more: false,
            next_cursor: None,
        },
    );
    core.send(Command::OpenChannel("C2".into()));
    wait_for(&core, &rx, |v| {
        v.selected.as_deref() == Some("C2")
            && v.messages.first().is_some_and(|m| m.author == "New U7")
    });
    let count = |id: &str| calls.lock().unwrap().iter().filter(|c| *c == id).count();
    assert_eq!((count("U1"), count("U7")), (1, 1));
}

#[test]
fn refetch_drops_messages_deleted_on_slack() {
    let store = cached_store();
    store
        .put_messages(
            "C1",
            &[
                cached_msg("C1", "1700000000.000100", "very old, deleted"),
                cached_msg("C1", "1700000060.000100", "kept"),
                cached_msg("C1", "1700000090.000100", "deleted"),
            ],
        )
        .unwrap();
    store
        .put_messages(
            "C2",
            &[
                cached_msg("C2", "1700000000.000100", "older than the page"),
                cached_msg("C2", "1700000060.000100", "kept"),
                cached_msg("C2", "1700000090.000100", "deleted"),
            ],
        )
        .unwrap();
    let mut f = fake(AuthResult::Ok);
    f.history.insert(
        "C1".into(),
        HistoryPage {
            messages: vec![
                api_msg("1700000120.000100", "U1", "fresh"),
                api_msg("1700000060.000100", "U1", "kept"),
            ],
            has_more: false,
            next_cursor: None,
        },
    );
    f.history.insert(
        "C2".into(),
        HistoryPage {
            messages: vec![
                api_msg("1700000120.000100", "U1", "fresh"),
                api_msg("1700000060.000100", "U1", "kept"),
            ],
            has_more: true,
            next_cursor: Some("next".into()),
        },
    );
    let (core, rx) = start(store, f);
    wait_for(&core, &rx, |v| v.status == Status::Ready);

    core.send(Command::OpenChannel("C1".into()));
    let v = wait_for(&core, &rx, |v| {
        v.selected.as_deref() == Some("C1") && texts(v).contains(&"fresh".to_string())
    });
    assert_eq!(texts(&v), ["kept", "fresh"]);

    core.send(Command::OpenChannel("C2".into()));
    let v = wait_for(&core, &rx, |v| {
        v.selected.as_deref() == Some("C2") && texts(v).contains(&"fresh".to_string())
    });
    assert_eq!(texts(&v), ["older than the page", "kept", "fresh"]);
}

#[test]
fn refresh_after_error_recovers_to_ready() {
    let f = fake(AuthResult::Unreachable);
    let auth = f.auth.clone();
    let (core, rx) = start(Store::open_in_memory().unwrap(), f);
    let v = wait_for(&core, &rx, |v| v.status != Status::Loading);
    assert_eq!(v.status, Status::Error("Can't reach Slack.".into()));

    *auth.lock().unwrap() = AuthResult::Ok;
    core.send(Command::Refresh);
    let v = wait_for(&core, &rx, |v| v.status == Status::Ready);
    assert_eq!(row_names(&v, 0), ["general", "news"]);
}

#[test]
fn emoji_list_retries_after_failure() {
    let mut f = fake(AuthResult::Ok);
    f.emoji_failures = Arc::new(AtomicUsize::new(1));
    f.emoji = vec![(
        "party".into(),
        slack_api::EmojiValue::Url(
            "https://emoji.slack-edge.com/T/party/1.png?t=xoxe-secret".into(),
        ),
    )];
    let (core, rx) = start(Store::open_in_memory().unwrap(), f);
    // The sidebar does not wait for the failed list.
    let v = wait_for(&core, &rx, |v| v.status == Status::Ready);
    assert!(v.custom_emoji.is_empty());

    core.send(Command::Refresh);
    let v = wait_for(&core, &rx, |v| !v.custom_emoji.is_empty());
    // The file token never reaches the key.
    assert_eq!(
        v.custom_emoji.resolve("party"),
        Some(CustomTarget::Image(MediaKey(
            "https://emoji.slack-edge.com/T/party/1.png".into()
        )))
    );
}

#[test]
fn history_success_clears_error() {
    let mut f = fake(AuthResult::Ok);
    f.history_errors
        .insert("C1".into(), "channel_not_found".into());
    let (core, rx) = start(cached_store(), f);
    wait_for(&core, &rx, |v| v.status == Status::Ready);

    core.send(Command::OpenChannel("C1".into()));
    let v = wait_for(&core, &rx, |v| matches!(v.status, Status::Error(_)));
    assert_eq!(
        v.status,
        Status::Error("This conversation is no longer available.".into())
    );

    core.send(Command::OpenChannel("C2".into()));
    wait_for(&core, &rx, |v| {
        v.selected.as_deref() == Some("C2") && v.status == Status::Ready
    });
}

#[test]
fn history_success_after_offline_start_runs_full_sync() {
    let f = fake(AuthResult::Unreachable);
    let auth = f.auth.clone();
    let (core, rx) = start(cached_store(), f);
    let v = wait_for(&core, &rx, |v| v.status != Status::Loading);
    assert_eq!(v.status, Status::Offline);
    assert_eq!(row_names(&v, 0), ["general"]);

    *auth.lock().unwrap() = AuthResult::Ok;
    core.send(Command::OpenChannel("C1".into()));
    let v = wait_for(&core, &rx, |v| v.status == Status::Ready);
    assert_eq!(row_names(&v, 0), ["general", "news"]);
    assert_eq!(v.sections[0].rows[1].mentions, 2);
}

#[test]
fn auth_test_url_becomes_api_base_only_on_slack_https() {
    let f = fake(AuthResult::Ok);
    let bases = f.api_bases.clone();
    let (core, rx) = start(cached_store(), f);
    wait_for(&core, &rx, |v| v.status == Status::Ready);
    assert_eq!(*bases.lock().unwrap(), ["https://acme.slack.com/api/"]);

    for url in [
        "http://acme.slack.com/",
        "https://evil.example/",
        "https://evilslack.com/",
        "https://slack.com.evil.example/",
    ] {
        let mut f = fake(AuthResult::Ok);
        f.auth_url = url.into();
        let bases = f.api_bases.clone();
        let (core, rx) = start(cached_store(), f);
        wait_for(&core, &rx, |v| v.status == Status::Ready);
        assert!(bases.lock().unwrap().is_empty(), "{url}");
    }
}

#[test]
fn bot_messages_show_username_then_app() {
    let mut bot = api_msg("1700000000.000100", "x", "deployed");
    bot.user = None;
    bot.username = Some("Deploy bot".into());
    bot.bot_id = Some("B1".into());
    let mut bare = api_msg("1700000060.000100", "x", "ping");
    bare.user = None;
    bare.bot_id = Some("B2".into());
    let mut f = fake(AuthResult::Ok);
    f.history.insert(
        "C1".into(),
        HistoryPage {
            messages: vec![bare, bot],
            has_more: false,
            next_cursor: None,
        },
    );
    let (core, rx) = start(cached_store(), f);
    wait_for(&core, &rx, |v| v.status == Status::Ready);
    core.send(Command::OpenChannel("C1".into()));
    let v = wait_for(&core, &rx, |v| v.messages.len() == 2);
    let authors: Vec<_> = v.messages.iter().map(|r| r.author.as_str()).collect();
    assert_eq!(authors, ["Deploy bot", "App"]);
}

/// A `client.userBoot` and `client.counts` with the real field layout (slack-api fixtures).
fn real_shaped(mut f: Fake) -> Fake {
    let fixture = |name: &str| {
        let path = format!(
            "{}/../slack-api/tests/fixtures/{name}",
            env!("CARGO_MANIFEST_DIR")
        );
        std::fs::read_to_string(path).unwrap()
    };
    f.boot = serde_json::from_str(&fixture("user_boot_real.json")).unwrap();
    f.counts = serde_json::from_str(&fixture("counts_real.json")).unwrap();
    for p in ["U0PEER1", "U0PEER2", "USLACKBOT"] {
        f.users.insert(p.into(), user(p, &format!("Peer {p}")));
    }
    f
}

#[test]
fn real_shaped_boot_fills_the_sidebar() {
    let (core, rx) = start(
        Store::open_in_memory().unwrap(),
        real_shaped(fake(AuthResult::Ok)),
    );
    let v = wait_for(&core, &rx, |v| v.status != Status::Loading);
    assert_eq!(v.status, Status::Ready);
    // Member channels without the archived one, newest first: the fixture's
    // `channel_sort` is `recent`.
    assert_eq!(v.sort, Sort::Recent);
    assert_eq!(row_names(&v, 0), ["beta-private", "alpha"]);
    // Open DMs, the unread closed one, and the open group DM.
    let mut dms: Vec<_> = v.sections[1].rows.iter().map(|r| r.id.as_str()).collect();
    dms.sort();
    assert_eq!(dms, ["D0PEER1", "D0PEER2", "D0SLACKBOT", "G0GROUPDM"]);
}

/// The app is ready as soon as boot and counts are in; the DM peers' names come after.
#[test]
fn sidebar_shows_before_peers_resolve() {
    let mut f = fake(AuthResult::Ok);
    let gate = Arc::new(Semaphore::new(0));
    f.user_gate = Some(gate.clone());
    // A peer already in the cache shows by name in that first publish.
    let store = Store::open_in_memory().unwrap();
    store
        .put_users(&[slack_store::UserRecord {
            id: "U1".into(),
            name: "u1".into(),
            real_name: String::new(),
            display_name: "Cached U1".into(),
            avatar_url: None,
            is_bot: false,
            deleted: false,
            ..Default::default()
        }])
        .unwrap();
    let (core, rx) = start(store, f);
    let v = wait_for(&core, &rx, |v| v.status == Status::Ready);
    assert_eq!(row_names(&v, 0), ["general", "news"]);
    let mut dms = row_names(&v, 1);
    dms.sort();
    assert_eq!(dms[0], "Cached U1");
    assert!(dms[1..].iter().all(|n| n == "Unknown user"), "{dms:?}");
    gate.add_permits(6);
    wait_for(&core, &rx, named);
}

#[test]
fn decode_failure_sets_error_status() {
    let mut f = fake(AuthResult::Ok);
    f.boot_undecodable = true;
    let (core, rx) = start(cached_store(), f);
    let v = wait_for(&core, &rx, |v| v.status != Status::Loading);
    assert_eq!(
        v.status,
        Status::Error("Slack sent a reply this app cannot read.".into())
    );
    assert_eq!(row_names(&v, 0), ["general"], "cache kept");
}

/// Every conversation is hidden by an explicit flag (left, archived, closed with no unreads):
/// a valid empty sidebar, not an error.
#[test]
fn explicitly_hidden_conversations_leave_an_empty_sidebar() {
    let mut f = fake(AuthResult::Ok);
    f.boot.channels[0].is_member = false;
    f.boot.channels[1].is_archived = true;
    f.boot.is_open.clear();
    for c in &mut f.boot.ims {
        c.is_open = Some(false);
    }
    f.counts.channels.clear();
    let (core, rx) = start(cached_store(), f);
    let v = wait_for(&core, &rx, |v| v.status != Status::Loading);
    assert_eq!(v.status, Status::Ready);
    assert!(v.sections.is_empty(), "{:?}", v.sections);
}

/// Conversations dropped for lack of any field this app reads (a DM without its own open
/// flag while others carry one): the reply's shape is unknown, so an error, and the cache stays.
#[test]
fn conversations_dropped_for_an_unknown_shape_are_an_error() {
    let mut f = fake(AuthResult::Ok);
    f.boot.channels.clear();
    f.boot.is_open.clear();
    f.boot.ims.truncate(2);
    f.boot.ims[0].is_open = Some(false);
    f.boot.ims[1].is_open = None;
    let (core, rx) = start(cached_store(), f);
    let v = wait_for(&core, &rx, |v| v.status != Status::Loading);
    assert_eq!(
        v.status,
        Status::Error("Slack sent a conversation list this app cannot read.".into())
    );
    assert_eq!(row_names(&v, 0), ["general"], "cache kept");
}
