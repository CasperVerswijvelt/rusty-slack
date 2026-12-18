//! Sync and demo, against a fake source and an in-memory store. No network.

use slack_api::{
    AuthTest, Conversation, ConversationCounts, ConversationKind as ApiKind, Counts, HistoryPage,
    Message, Team, User, UserBoot,
};
use slack_core::*;
use slack_store::{ConversationKind, ConversationRecord, MessageRecord, Store, WorkspaceRecord};
use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::Semaphore;

#[derive(Clone, Copy)]
enum AuthResult {
    Ok,
    Revoked,
    Unreachable,
}

struct Fake {
    auth: Arc<Mutex<AuthResult>>,
    auth_url: String,
    /// API bases sync asked for, in order.
    api_bases: Arc<Mutex<Vec<String>>>,
    /// Channels whose history fails with this Slack error code.
    history_errors: HashMap<String, String>,
    boot: UserBoot,
    counts: Counts,
    history: HashMap<String, HistoryPage>,
    /// `history_before` answers by (channel, latest).
    older: HashMap<(String, String), HistoryPage>,
    /// `history_before` calls as "channel latest".
    older_calls: Arc<Mutex<Vec<String>>>,
    /// Pages here win over `history`.
    history_now: Arc<Mutex<HashMap<String, HistoryPage>>>,
    /// When set, `counts` answers this instead of `counts`.
    counts_now: Arc<Mutex<Option<Counts>>>,
    users: HashMap<String, User>,
    /// `client.userBoot` answers with a reply that does not decode.
    boot_undecodable: bool,
    /// When set, `auth_test` waits for a permit.
    auth_gate: Option<Arc<Semaphore>>,
    /// When set, `conversation_history` waits for a permit.
    history_gate: Option<Arc<Semaphore>>,
    /// When set, `user_info` waits for a permit.
    user_gate: Option<Arc<Semaphore>>,
    user_calls: Arc<Mutex<Vec<String>>>,
    in_flight: Arc<AtomicUsize>,
    max_in_flight: Arc<AtomicUsize>,
    /// `conversations.replies` pages by thread ts; cursor "p<n>" asks for page n.
    threads: HashMap<String, Vec<HistoryPage>>,
    /// When set, every thread has more: each page holds `limit` new replies.
    endless_threads: bool,
    /// `replies` calls as "channel ts cursor".
    replies_calls: Arc<Mutex<Vec<String>>>,
    /// When set, `replies` waits for a permit.
    replies_gate: Option<Arc<Semaphore>>,
}

/// A real transport error: a connection to a closed local port.
async fn http_error() -> slack_api::Error {
    let client = slack_api::Client::new(
        slack_api::Session::new("t", "d"),
        "http://127.0.0.1:1/api/".parse().unwrap(),
        "test",
    );
    let err = client.auth_test().await.unwrap_err();
    assert!(matches!(err, slack_api::Error::Http(_)), "{err:?}");
    err
}

impl SlackSource for Fake {
    async fn auth_test(&self) -> slack_api::Result<AuthTest> {
        if let Some(g) = &self.auth_gate {
            g.acquire().await.unwrap().forget();
        }
        let auth = *self.auth.lock().unwrap();
        match auth {
            AuthResult::Ok => Ok(AuthTest {
                user_id: "U0".into(),
                team_id: "T1".into(),
                team: "Acme".into(),
                url: self.auth_url.parse().unwrap(),
                user: Some("me".into()),
            }),
            AuthResult::Revoked => Err(slack_api::Error::InvalidAuth),
            AuthResult::Unreachable => Err(http_error().await),
        }
    }
    async fn user_boot(&self) -> slack_api::Result<UserBoot> {
        if self.boot_undecodable {
            let e = serde_json::from_str::<UserBoot>(r#"{"self":1}"#).unwrap_err();
            return Err(slack_api::Error::Decode(e));
        }
        Ok(self.boot.clone())
    }
    async fn counts(&self) -> slack_api::Result<Counts> {
        let now = self.counts_now.lock().unwrap().clone();
        Ok(now.unwrap_or_else(|| self.counts.clone()))
    }
    async fn history_before(
        &self,
        channel: &str,
        latest: &str,
        _limit: u32,
    ) -> slack_api::Result<HistoryPage> {
        self.older_calls
            .lock()
            .unwrap()
            .push(format!("{channel} {latest}"));
        let key = (channel.to_string(), latest.to_string());
        Ok(self.older.get(&key).cloned().unwrap_or(HistoryPage {
            messages: vec![],
            has_more: false,
            next_cursor: None,
        }))
    }
    async fn conversation_history(
        &self,
        channel: &str,
        _limit: u32,
        _cursor: Option<&str>,
    ) -> slack_api::Result<HistoryPage> {
        if let Some(g) = &self.history_gate {
            g.acquire().await.unwrap().forget();
        }
        if let Some(code) = self.history_errors.get(channel) {
            return Err(slack_api::Error::Slack { code: code.clone() });
        }
        if let Some(p) = self.history_now.lock().unwrap().get(channel) {
            return Ok(p.clone());
        }
        Ok(self.history.get(channel).cloned().unwrap_or(HistoryPage {
            messages: vec![],
            has_more: false,
            next_cursor: None,
        }))
    }
    async fn replies(
        &self,
        channel: &str,
        ts: &str,
        limit: u32,
        cursor: Option<&str>,
    ) -> slack_api::Result<HistoryPage> {
        if let Some(g) = &self.replies_gate {
            g.acquire().await.unwrap().forget();
        }
        self.replies_calls
            .lock()
            .unwrap()
            .push(format!("{channel} {ts} {}", cursor.unwrap_or("-")));
        let n: usize = cursor.map_or(0, |c| c.trim_start_matches('p').parse().unwrap());
        if self.endless_threads {
            let parent = api_msg(ts, "U1", "parent");
            let base: u64 = ts.split('.').next().unwrap().parse().unwrap();
            let replies = (0..limit as u64).map(|i| {
                let k = n as u64 * limit as u64 + i + 1;
                Message {
                    thread_ts: Some(ts.into()),
                    ..api_msg(&format!("{}.000100", base + k), "U2", &format!("r{k}"))
                }
            });
            return Ok(HistoryPage {
                messages: std::iter::once(parent).chain(replies).collect(),
                has_more: true,
                next_cursor: Some(format!("p{}", n + 1)),
            });
        }
        Ok(self
            .threads
            .get(ts)
            .and_then(|p| p.get(n))
            .cloned()
            .unwrap_or(HistoryPage {
                messages: vec![],
                has_more: false,
                next_cursor: None,
            }))
    }
    fn set_api_base(&self, api_base: url::Url) {
        self.api_bases.lock().unwrap().push(api_base.to_string());
    }
    async fn user_info(&self, user: &str) -> slack_api::Result<User> {
        if let Some(g) = &self.user_gate {
            g.acquire().await.unwrap().forget();
        }
        self.user_calls.lock().unwrap().push(user.to_string());
        let now = self.in_flight.fetch_add(1, Ordering::SeqCst) + 1;
        self.max_in_flight.fetch_max(now, Ordering::SeqCst);
        for _ in 0..3 {
            tokio::task::yield_now().await;
        }
        self.in_flight.fetch_sub(1, Ordering::SeqCst);
        self.users
            .get(user)
            .cloned()
            .ok_or_else(|| slack_api::Error::Slack {
                code: "user_not_found".into(),
            })
    }
}

fn user(id: &str, display: &str) -> User {
    User {
        id: id.into(),
        name: id.to_lowercase(),
        real_name: None,
        display_name: Some(display.into()),
        is_bot: false,
        deleted: false,
    }
}

fn api_conv(id: &str, name: &str, kind: ApiKind, peer: Option<&str>) -> Conversation {
    Conversation {
        id: id.into(),
        name: name.into(),
        kind,
        is_private: kind != ApiKind::Channel,
        is_archived: false,
        is_member: true,
        is_open: None,
        user: peer.map(Into::into),
        members: vec![],
        latest: None,
        last_read: None,
    }
}

fn api_msg(ts: &str, user: &str, text: &str) -> Message {
    Message {
        ts: ts.into(),
        user: Some(user.into()),
        text: text.into(),
        edited: false,
        reply_count: 0,
        thread_ts: None,
        latest_reply: None,
        subtype: None,
        bot_id: None,
        username: None,
        reactions: Vec::new(),
    }
}

/// Channels `general` and `news`, DMs with U1..U6, all peers known to `users.info`.
fn fake(auth: AuthResult) -> Fake {
    let peers = ["U1", "U2", "U3", "U4", "U5", "U6"];
    let ims: Vec<_> = peers
        .iter()
        .enumerate()
        .map(|(i, p)| api_conv(&format!("D{}", i + 1), "", ApiKind::Im, Some(p)))
        .collect();
    let boot = UserBoot {
        self_user: user("U0", "me"),
        team: Team {
            id: "T1".into(),
            name: "Acme".into(),
            domain: None,
            url: None,
        },
        channels: vec![
            api_conv("C1", "general", ApiKind::Channel, None),
            api_conv("C2", "news", ApiKind::Channel, None),
        ],
        is_open: ims.iter().map(|c| c.id.clone()).collect(),
        ims,
        mpims: vec![],
    };
    let counts = Counts {
        channels: vec![ConversationCounts {
            id: "C2".into(),
            has_unreads: true,
            mention_count: 2,
            latest: Some("1700000500.000100".into()),
            last_read: None,
        }],
        mpims: vec![],
        ims: vec![],
    };
    Fake {
        auth: Arc::new(Mutex::new(auth)),
        auth_url: "https://acme.slack.com/".into(),
        api_bases: Arc::default(),
        history_errors: HashMap::new(),
        boot,
        counts,
        history: HashMap::new(),
        older: HashMap::new(),
        older_calls: Arc::default(),
        history_now: Arc::default(),
        counts_now: Arc::default(),
        users: peers
            .iter()
            .map(|p| (p.to_string(), user(p, &format!("Peer {p}"))))
            .collect(),
        boot_undecodable: false,
        auth_gate: None,
        history_gate: None,
        user_gate: None,
        user_calls: Arc::default(),
        in_flight: Arc::default(),
        max_in_flight: Arc::default(),
        threads: HashMap::new(),
        endless_threads: false,
        replies_calls: Arc::default(),
        replies_gate: None,
    }
}

fn cached_store() -> Store {
    let store = Store::open_in_memory().unwrap();
    store
        .put_workspace(&WorkspaceRecord {
            team_id: "T1".into(),
            team_name: "Acme cached".into(),
            team_url: "https://acme.slack.com/".into(),
            self_user_id: "U0".into(),
        })
        .unwrap();
    store
        .put_conversations(&[ConversationRecord {
            id: "C1".into(),
            name: "general".into(),
            kind: ConversationKind::Channel,
            is_private: false,
            unread: false,
            mentions: 0,
            latest_ts: None,
            dm_peer: None,
            mpim_members: vec![],
            last_read: None,
        }])
        .unwrap();
    store
}

fn start(store: Store, fake: Fake) -> (Core, Receiver<()>) {
    let (tx, rx) = channel();
    let tx = Mutex::new(tx);
    let core = Core::start_with(store, fake, chrono_tz::Europe::Brussels, move || {
        let _ = tx.lock().unwrap().send(());
    });
    (core, rx)
}

/// Waits for a publish whose view satisfies `pred`.
fn wait_for(core: &Core, rx: &Receiver<()>, pred: impl Fn(&ViewState) -> bool) -> Arc<ViewState> {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let v = core.view();
        if pred(&v) {
            return v;
        }
        let left = deadline.saturating_duration_since(Instant::now());
        if rx.recv_timeout(left).is_err() {
            panic!("no matching publish; last view: {:?}", core.view());
        }
    }
}

fn row_names(v: &ViewState, section: usize) -> Vec<String> {
    v.sections[section]
        .rows
        .iter()
        .map(|r| r.name.clone())
        .collect()
}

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
    let v = wait_for(&core, &rx, |v| v.status == Status::Ready);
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
fn invalid_auth_sets_signed_out() {
    let (core, rx) = start(cached_store(), fake(AuthResult::Revoked));
    let v = wait_for(&core, &rx, |v| v.status != Status::Loading);
    assert_eq!(v.status, Status::SignedOut);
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
        matches!(&v.status, Status::Error(m) if m == "Cannot reach Slack."),
        "{v:?}"
    );
}

#[test]
fn open_channel_shows_cache_then_fetched() {
    let store = cached_store();
    let cached = |ts: &str, text: &str| MessageRecord {
        channel: "C1".into(),
        ts: ts.into(),
        user: Some("U1".into()),
        text: text.into(),
        edited: false,
        reply_count: 0,
        subtype: None,
        author_name: None,
        thread_ts: None,
        latest_reply: None,
        reactions: vec![],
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
    wait_for(&core, &rx, |v| v.status == Status::Ready);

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

fn cached_msg(channel: &str, ts: &str, text: &str) -> MessageRecord {
    MessageRecord {
        channel: channel.into(),
        ts: ts.into(),
        user: Some("U1".into()),
        text: text.into(),
        edited: false,
        reply_count: 0,
        subtype: None,
        author_name: None,
        thread_ts: None,
        latest_reply: None,
        reactions: vec![],
    }
}

fn texts(v: &ViewState) -> Vec<String> {
    v.messages
        .iter()
        .flat_map(|r| &r.spans)
        .map(|s| match s {
            Span::Text { text, .. } => text.clone(),
            other => format!("{other:?}"),
        })
        .collect()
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
    assert_eq!(v.status, Status::Error("Cannot reach Slack.".into()));

    *auth.lock().unwrap() = AuthResult::Ok;
    core.send(Command::Refresh);
    let v = wait_for(&core, &rx, |v| v.status == Status::Ready);
    assert_eq!(row_names(&v, 0), ["general", "news"]);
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
        Status::Error("Slack returned an error: channel_not_found".into())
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
fn bot_messages_show_username_then_bot_id() {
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
    assert_eq!(authors, ["Deploy bot", "B2"]);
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
    // Member channels without the archived one.
    assert_eq!(row_names(&v, 0), ["alpha", "beta-private"]);
    // Open DMs, the unread closed one, and the open group DM.
    let mut dms: Vec<_> = v.sections[1].rows.iter().map(|r| r.id.as_str()).collect();
    dms.sort();
    assert_eq!(dms, ["D0PEER1", "D0PEER2", "D0SLACKBOT", "G0GROUPDM"]);
}

/// The sidebar shows as soon as boot and counts are in, before DM peers resolve.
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
        }])
        .unwrap();
    let (core, rx) = start(store, f);
    let v = wait_for(&core, &rx, |v| v.sections.len() == 2);
    assert_eq!(v.status, Status::Loading);
    assert_eq!(row_names(&v, 0), ["general", "news"]);
    assert!(row_names(&v, 1).contains(&"Cached U1".to_string()), "{v:?}");
    gate.add_permits(6);
    wait_for(&core, &rx, |v| v.status == Status::Ready);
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

/// A session store whose Keychain read waits until the test lets it go.
struct SlowSessions {
    teams: Vec<String>,
    release: Mutex<Receiver<()>>,
}

impl slack_auth::SessionStore for SlowSessions {
    fn save(&self, _: &slack_auth::StoredSession) -> slack_auth::Result<()> {
        Ok(())
    }
    fn load_all(&self) -> slack_auth::Result<Vec<slack_auth::StoredSession>> {
        let _ = self.release.lock().unwrap().recv();
        Ok(Vec::new())
    }
    fn delete(&self, _: &str) -> slack_auth::Result<()> {
        Ok(())
    }
    fn team_ids(&self) -> slack_auth::Result<Vec<String>> {
        Ok(self.teams.clone())
    }
}

#[test]
fn cached_state_shows_before_session_loads() {
    let dir = std::env::temp_dir().join(format!("slack-core-launch-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let cache = Store::open(&dir.join("cache-T1.sqlite")).unwrap();
    cache
        .put_conversations(&[ConversationRecord {
            id: "C1".into(),
            name: "general".into(),
            kind: ConversationKind::Channel,
            is_private: false,
            unread: false,
            mentions: 0,
            latest_ts: None,
            dm_peer: None,
            mpim_members: vec![],
            last_read: None,
        }])
        .unwrap();
    drop(cache);

    let (release, wait) = channel();
    let sessions = SlowSessions {
        teams: vec!["T1".into()],
        release: Mutex::new(wait),
    };
    let (tx, rx) = channel();
    let tx = Mutex::new(tx);
    let started = Instant::now();
    let core = Core::launch(dir.clone(), sessions, chrono_tz::UTC, move || {
        let _ = tx.lock().unwrap().send(());
    });
    assert!(
        started.elapsed() < Duration::from_millis(500),
        "launch returned at once"
    );
    assert_eq!(core.view().status, Status::Loading);

    // The Keychain read is still waiting: the cache shows anyway.
    let v = wait_for(&core, &rx, |v| !v.sections.is_empty());
    assert_eq!(v.status, Status::Loading);
    assert_eq!(row_names(&v, 0), ["general"]);

    // No session in the Keychain: the sign-in screen's status.
    release.send(()).unwrap();
    let v = wait_for(&core, &rx, |v| v.status != Status::Loading);
    assert_eq!(v.status, Status::NoSession);
    drop(core);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A session store that lists `teams` and answers each `load_all` with the next of `loads`
/// (the last repeats), after `gate` lets it go when set.
struct ScriptedSessions {
    teams: Vec<String>,
    loads: Mutex<Vec<slack_auth::Result<Vec<slack_auth::StoredSession>>>>,
    gate: Option<Mutex<Receiver<()>>>,
    calls: Arc<AtomicUsize>,
}

impl slack_auth::SessionStore for ScriptedSessions {
    fn save(&self, _: &slack_auth::StoredSession) -> slack_auth::Result<()> {
        Ok(())
    }
    fn load_all(&self) -> slack_auth::Result<Vec<slack_auth::StoredSession>> {
        if let Some(g) = &self.gate {
            let _ = g.lock().unwrap().recv_timeout(Duration::from_secs(10));
        }
        self.calls.fetch_add(1, Ordering::SeqCst);
        let mut loads = self.loads.lock().unwrap();
        if loads.len() > 1 {
            return loads.remove(0);
        }
        match &loads[0] {
            Ok(s) => Ok(s.clone()),
            Err(_) => Err(slack_auth::Error::Keychain("denied".into())),
        }
    }
    fn delete(&self, _: &str) -> slack_auth::Result<()> {
        Ok(())
    }
    fn team_ids(&self) -> slack_auth::Result<Vec<String>> {
        Ok(self.teams.clone())
    }
}

fn temp_dir(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("slack-core-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn launch(dir: &std::path::Path, sessions: ScriptedSessions) -> (Core, Receiver<()>) {
    let (tx, rx) = channel();
    let tx = Mutex::new(tx);
    let core = Core::launch(dir.to_path_buf(), sessions, chrono_tz::UTC, move || {
        let _ = tx.lock().unwrap().send(());
    });
    (core, rx)
}

/// A denied or failed Keychain read is an error with a retry, never the sign-in screen (which
/// could overwrite a session that still exists). "Try again" reads the Keychain again.
#[test]
fn keychain_read_failure_is_an_error_not_sign_in() {
    let dir = temp_dir("keychain-fail");
    let calls = Arc::new(AtomicUsize::new(0));
    let sessions = ScriptedSessions {
        teams: vec![],
        loads: Mutex::new(vec![
            Err(slack_auth::Error::Keychain("denied".into())),
            Ok(vec![]),
        ]),
        gate: None,
        calls: calls.clone(),
    };
    let (core, rx) = launch(&dir, sessions);
    let v = wait_for(&core, &rx, |v| v.status != Status::Loading);
    assert_eq!(
        v.status,
        Status::Error("Could not read your saved Slack session from the Keychain.".into())
    );

    core.send(Command::Refresh);
    let v = wait_for(&core, &rx, |v| v.status == Status::NoSession);
    assert_eq!(v.status, Status::NoSession);
    assert_eq!(calls.load(Ordering::SeqCst), 2, "retried the Keychain read");
    drop(core);
    let _ = std::fs::remove_dir_all(&dir);
}

fn cache_with(dir: &std::path::Path, team: &str, id: &str, name: &str) {
    let cache = Store::open(&dir.join(format!("cache-{team}.sqlite"))).unwrap();
    cache
        .put_conversations(&[ConversationRecord {
            id: id.into(),
            name: name.into(),
            kind: ConversationKind::Channel,
            is_private: false,
            unread: false,
            mentions: 0,
            latest_ts: None,
            dm_peer: None,
            mpim_members: vec![],
            last_read: None,
        }])
        .unwrap();
}

/// sessions.json lists A then B but only B has a Keychain item: B's cache replaces A's preview
/// before B syncs, and a channel of A opened during the preview never reaches B's Core.
#[test]
fn launch_switches_to_the_team_whose_session_loads() {
    let dir = temp_dir("launch-switch");
    cache_with(&dir, "TA", "CA1", "alpha-room");
    cache_with(&dir, "TB", "CB1", "beta-room");
    let session_b = slack_auth::StoredSession {
        team_id: "TB".into(),
        team_name: "Beta".into(),
        // A closed local port: sync fails at once, never the network.
        team_url: "http://127.0.0.1:1/".parse().unwrap(),
        token: secrecy::SecretString::from("t"),
        d_cookie: secrecy::SecretString::from("d"),
    };
    let (release, wait) = channel();
    let sessions = ScriptedSessions {
        teams: vec!["TA".into(), "TB".into()],
        loads: Mutex::new(vec![Ok(vec![session_b])]),
        gate: Some(Mutex::new(wait)),
        calls: Arc::default(),
    };
    // Every published view, in order.
    let seen: Arc<Mutex<Vec<Arc<ViewState>>>> = Arc::default();
    let cell: Arc<std::sync::OnceLock<std::sync::Weak<Core>>> = Arc::default();
    let (tx, rx) = channel();
    let tx = Mutex::new(tx);
    let (seen2, cell2) = (seen.clone(), cell.clone());
    let core = Arc::new(Core::launch(
        dir.clone(),
        sessions,
        chrono_tz::UTC,
        move || {
            if let Some(core) = cell2.get().and_then(std::sync::Weak::upgrade) {
                seen2.lock().unwrap().push(core.view());
            }
            let _ = tx.lock().unwrap().send(());
        },
    ));
    cell.set(Arc::downgrade(&core)).unwrap();

    let v = wait_for(&core, &rx, |v| !v.sections.is_empty());
    assert_eq!(row_names(&v, 0), ["alpha-room"], "A's cache previews");
    core.send(Command::OpenChannel("CA1".into()));

    release.send(()).unwrap();
    let v = wait_for(&core, &rx, |v| v.status != Status::Loading);
    assert_eq!(row_names(&v, 0), ["beta-room"]);
    let switched = seen.lock().unwrap().iter().any(|v| {
        v.status == Status::Loading && !v.sections.is_empty() && row_names(v, 0) == ["beta-room"]
    });
    assert!(switched, "B's cache published before its sync ended");
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(core.view().selected, None, "A's channel never opened in B");
    drop(core);
    let _ = std::fs::remove_dir_all(&dir);
}

#[derive(Default)]
struct Kinds {
    bold: bool,
    italic: bool,
    strike: bool,
    code: bool,
    code_block: bool,
    link_label: bool,
    link_bare: bool,
    user_known: bool,
    user_unknown: bool,
    channel: bool,
    emoji: bool,
    emoji_alias: bool,
    emoji_unknown: bool,
    entity: bool,
}

#[test]
fn demo_start_is_complete_and_selects_firehose() {
    let (tx, rx) = channel();
    let tx = Mutex::new(tx);
    let core = Core::start(
        std::env::temp_dir(),
        Source::Demo { live: false },
        chrono_tz::Europe::Brussels,
        move || {
            let _ = tx.lock().unwrap().send(());
        },
    );
    let v = core.view();
    assert_eq!(v.status, Status::Ready);
    assert_eq!(v.channel_title, "#firehose");
    assert_eq!(v.messages.len(), 10_000);
    assert_eq!(v.sections.len(), 2);
    assert_eq!(v.sections[0].rows.len(), 4);
    assert_eq!(v.sections[1].rows.len(), 3);
    let firehose = v.sections[0]
        .rows
        .iter()
        .find(|r| r.name == "firehose")
        .unwrap();
    assert_eq!(v.selected.as_deref(), Some(firehose.id.as_str()));

    let mut k = Kinds::default();
    for row in &v.messages {
        for s in &row.spans {
            match s {
                Span::Text { text, style } => {
                    k.bold |= style.bold;
                    k.italic |= style.italic;
                    k.strike |= style.strike;
                    k.code |= style.code;
                    k.emoji_unknown |= text.contains(":not_a_real_emoji:");
                    k.entity |= text.contains('&') || text.contains('<');
                }
                Span::CodeBlock(_) => k.code_block = true,
                Span::Link { url, text } => {
                    k.link_label |= url != text;
                    k.link_bare |= url == text;
                }
                Span::UserMention { id, name } => {
                    k.user_known |= id != name;
                    k.user_unknown |= id == name;
                }
                Span::ChannelMention { id, name } => k.channel |= id != name,
                Span::Emoji(e) => {
                    k.emoji |= e.unicode.is_some();
                    k.emoji_alias |= e.name == "thumbsup" && e.unicode.is_some();
                }
            }
        }
    }
    let k = [
        k.bold,
        k.italic,
        k.strike,
        k.code,
        k.code_block,
        k.link_label,
        k.link_bare,
        k.user_known,
        k.user_unknown,
        k.channel,
        k.emoji,
        k.emoji_alias,
        k.emoji_unknown,
        k.entity,
    ];
    assert_eq!(k, [true; 14]);
    let days = v
        .messages
        .iter()
        .filter(|r| r.day_separator.is_some())
        .count();
    assert!(days >= 3, "{days} days");
    assert!(v.messages.iter().any(|r| !r.show_header));
    let authors: std::collections::HashSet<_> = v.messages.iter().map(|r| &r.author).collect();
    assert!(authors.len() >= 4);

    let general = v.sections[0]
        .rows
        .iter()
        .find(|r| r.name == "general")
        .unwrap()
        .id
        .clone();
    core.send(Command::OpenChannel(general.clone()));
    let v = wait_for(&core, &rx, |v| v.selected.as_deref() == Some(&general));
    assert_eq!(v.channel_title, "#general");
    assert!(!v.messages.is_empty() && v.messages.len() < 10_000);
}

fn page(msgs: &[(&str, &str, &str)], has_more: bool) -> HistoryPage {
    // Newest first, as Slack returns them.
    HistoryPage {
        messages: msgs
            .iter()
            .rev()
            .map(|(ts, u, text)| api_msg(ts, u, text))
            .collect(),
        has_more,
        next_cursor: has_more.then(|| "next".into()),
    }
}

fn open(core: &Core, rx: &Receiver<()>, id: &str, n: usize) -> Arc<ViewState> {
    core.send(Command::OpenChannel(id.into()));
    wait_for(core, rx, |v| {
        v.selected.as_deref() == Some(id) && v.messages.len() == n
    })
}

fn counts_for(id: &str, last_read: Option<&str>) -> Counts {
    Counts {
        channels: vec![ConversationCounts {
            id: id.into(),
            has_unreads: last_read != Some("1700000300.000100"),
            mention_count: 0,
            latest: Some("1700000300.000100".into()),
            last_read: last_read.map(Into::into),
        }],
        mpims: vec![],
        ims: vec![],
    }
}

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

fn unread_fake(last_read: &str) -> Fake {
    let mut f = fake(AuthResult::Ok);
    f.counts = counts_for("C1", Some(last_read));
    f.history.insert(
        "C1".into(),
        page(
            &[
                ("1700000100.000100", "U1", "read"),
                ("1700000200.000100", "U2", "new"),
                ("1700000300.000100", "U1", "newer"),
            ],
            false,
        ),
    );
    f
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
    let dir = temp_dir("last-read-kept");
    let path = dir.join("cache.sqlite");
    let store = Store::open(&path).unwrap();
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
    let _ = std::fs::remove_dir_all(&dir);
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

/// A thread page: parent first, then replies oldest first, as Slack returns them.
fn thread_page(parent: &str, replies: &[(&str, &str, &str)], more: Option<&str>) -> HistoryPage {
    let parent = Message {
        thread_ts: Some(parent.into()),
        reply_count: replies.len() as u32,
        ..api_msg(parent, "U1", "parent")
    };
    let replies = replies.iter().map(|(ts, u, text)| Message {
        thread_ts: Some(parent.ts.clone()),
        ..api_msg(ts, u, text)
    });
    HistoryPage {
        messages: std::iter::once(parent.clone()).chain(replies).collect(),
        has_more: more.is_some(),
        next_cursor: more.map(Into::into),
    }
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

#[test]
fn thread_pages_until_done_capped_at_1000() {
    let mut f = fake(AuthResult::Ok);
    f.threads.insert(
        ROOT.into(),
        vec![
            thread_page(ROOT, &[("1700000120.000100", "U2", "one")], Some("p1")),
            thread_page(ROOT, &[("1700000130.000100", "U2", "two")], None),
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
    assert_eq!(rows.len(), 1001, "the parent and the first 1000 replies");
    assert_eq!(rows[1000].ts, "1700001100.000100");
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
    wait_for(&core, &rx, |v| v.status == Status::Ready);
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
        seen.push((t.title.clone(), t.broadcast_label.clone()));
    }
    assert_eq!(
        seen,
        [
            ("#general".to_string(), "Also send to #general".to_string()),
            (
                "Peer U1".to_string(),
                "Also send as direct message".to_string()
            ),
            (
                "Peer U1, Peer U2".to_string(),
                "Also send to the group".to_string()
            ),
        ]
    );
    // A conversation not in the sidebar opens no thread.
    core.send(Command::OpenThread {
        channel: "C404".into(),
        ts: ROOT.into(),
    });
    core.send(Command::OpenChannel("C2".into()));
    let v = wait_for(&core, &rx, |v| v.selected.as_deref() == Some("C2"));
    assert_eq!(v.thread.as_ref().map(|t| t.channel.as_str()), Some("G1"));
}

fn start_demo() -> (Core, Receiver<()>) {
    let (tx, rx) = channel();
    let tx = Mutex::new(tx);
    let core = Core::start(
        std::env::temp_dir(),
        Source::Demo { live: false },
        chrono_tz::Europe::Brussels,
        move || {
            let _ = tx.lock().unwrap().send(());
        },
    );
    (core, rx)
}

fn demo_id(v: &ViewState, name: &str) -> String {
    v.sections
        .iter()
        .flat_map(|s| &s.rows)
        .find(|r| r.name == name)
        .unwrap()
        .id
        .clone()
}

#[test]
fn demo_runs_through_the_normal_loop() {
    let (core, rx) = start_demo();
    let general = demo_id(&core.view(), "general");
    core.send(Command::OpenChannel(general.clone()));
    let v = wait_for(&core, &rx, |v| v.selected.as_deref() == Some(&general));
    let first = v.messages.len();
    assert!(v.has_older, "older pages in #general");
    // Older pages come from the demo source until the start of the history.
    let mut pages = 0;
    let mut v = v;
    while v.has_older {
        let n = v.messages.len();
        core.send(Command::LoadOlder);
        v = wait_for(&core, &rx, |v| v.messages.len() > n || !v.has_older);
        pages += 1;
        assert!(pages < 10, "paging never ends");
    }
    assert!(pages >= 2, "{pages} older pages");
    assert!(v.messages.len() > first);
    // A refresh syncs against the demo source and stays ready.
    core.send(Command::Refresh);
    core.send(Command::OpenChannel(general.clone()));
    let v = wait_for(&core, &rx, |v| v.status == Status::Ready);
    assert_eq!(v.workspace_name, "Demo workspace");
}

#[test]
fn demo_thread_has_replies() {
    let (core, rx) = start_demo();
    let general = demo_id(&core.view(), "general");
    core.send(Command::OpenChannel(general.clone()));
    let v = wait_for(&core, &rx, |v| {
        v.selected.as_deref() == Some(&general) && !v.messages.is_empty()
    });
    assert!(
        v.messages.iter().any(|r| r.broadcast),
        "a broadcast reply in #general"
    );
    let parents: Vec<_> = v
        .messages
        .iter()
        .filter(|r| r.reply_count > 0)
        .map(|r| (r.ts.clone(), r.reply_count))
        .collect();
    assert!(!parents.is_empty());
    let mut own = false;
    let mut broadcast = false;
    for (ts, count) in parents {
        core.send(Command::OpenThread {
            channel: general.clone(),
            ts: ts.clone(),
        });
        let v = wait_for(&core, &rx, |v| {
            v.thread.as_ref().is_some_and(|t| t.root_ts == ts)
        });
        let t = v.thread.as_ref().unwrap();
        assert_eq!(t.rows.len(), count as usize + 1, "parent and its replies");
        assert_eq!(t.broadcast_label, "Also send to #general");
        own |= t.rows.iter().skip(1).any(|r| r.is_own);
        broadcast |= t.rows.iter().any(|r| r.broadcast);
    }
    assert!(own, "some replies are yours");
    assert!(broadcast, "one reply was also sent to the channel");
}

#[test]
fn demo_shows_divider_and_reactions() {
    let (core, rx) = start_demo();
    let v = core.view();
    assert!(
        v.messages.iter().any(|r| r.new_divider),
        "#firehose is unread"
    );
    let tail = &v.messages[v.messages.len() - 40..];
    assert!(
        tail.iter().all(|r| r.reactions.is_empty()),
        "first screen as before"
    );
    let random = demo_id(&v, "random");
    core.send(Command::OpenChannel(random.clone()));
    let v = wait_for(&core, &rx, |v| v.selected.as_deref() == Some(&random));
    assert!(
        v.messages.iter().any(|r| r.new_divider),
        "#random is unread"
    );

    let general = demo_id(&v, "general");
    core.send(Command::OpenChannel(general.clone()));
    let v = wait_for(&core, &rx, |v| v.selected.as_deref() == Some(&general));
    let reactions: Vec<_> = v.messages.iter().flat_map(|r| &r.reactions).collect();
    assert!(
        reactions
            .iter()
            .any(|r| r.emoji.name == "+1" && r.mine && r.emoji.unicode.is_some())
    );
    assert!(reactions.iter().any(|r| !r.mine));
    assert!(
        reactions.iter().any(|r| r.emoji.unicode.is_none()),
        "a custom emoji, drawn as text"
    );
}
