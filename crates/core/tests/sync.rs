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
    users: HashMap<String, User>,
    /// When set, `auth_test` waits for a permit.
    auth_gate: Option<Arc<Semaphore>>,
    /// When set, `conversation_history` waits for a permit.
    history_gate: Option<Arc<Semaphore>>,
    user_calls: Arc<Mutex<Vec<String>>>,
    in_flight: Arc<AtomicUsize>,
    max_in_flight: Arc<AtomicUsize>,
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
        Ok(self.boot.clone())
    }
    async fn counts(&self) -> slack_api::Result<Counts> {
        Ok(self.counts.clone())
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
        Ok(self.history.get(channel).cloned().unwrap_or(HistoryPage {
            messages: vec![],
            has_more: false,
            next_cursor: None,
        }))
    }
    fn set_api_base(&self, api_base: url::Url) {
        self.api_bases.lock().unwrap().push(api_base.to_string());
    }
    async fn user_info(&self, user: &str) -> slack_api::Result<User> {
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
        subtype: None,
        bot_id: None,
        username: None,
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
        users: peers
            .iter()
            .map(|p| (p.to_string(), user(p, &format!("Peer {p}"))))
            .collect(),
        auth_gate: None,
        history_gate: None,
        user_calls: Arc::default(),
        in_flight: Arc::default(),
        max_in_flight: Arc::default(),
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
        Source::Demo,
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
                Span::Emoji { name, unicode } => {
                    k.emoji |= unicode.is_some();
                    k.emoji_alias |= name == "thumbsup" && unicode.is_some();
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
