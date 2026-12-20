//! Sync and demo, against a fake source and an in-memory store. No network.

use slack_api::{
    AuthTest, Conversation, ConversationCounts, ConversationKind as ApiKind, Counts, HistoryPage,
    Message, Team, User, UserBoot,
};
use slack_core::*;
use slack_store::{
    ConversationKind, ConversationRecord, MessageRecord, Store, UserRecord, WorkspaceRecord,
};
use std::collections::{HashMap, HashSet};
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
    /// Rate limited with a `Retry-After` beyond the client's cap (no retry).
    Limited,
}

/// Gated `conversation_history` answers, taken in call order.
type HistoryQueue = Arc<Mutex<std::collections::VecDeque<(Arc<Semaphore>, HistoryPage)>>>;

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
    /// `history_range` answers by (channel, latest).
    older: HashMap<(String, String), HistoryPage>,
    /// `history_range` calls as "channel latest".
    older_calls: Arc<Mutex<Vec<String>>>,
    /// Pages here win over `history`.
    history_now: Arc<Mutex<HashMap<String, HistoryPage>>>,
    /// When set, `counts` answers this instead of `counts`.
    counts_now: Arc<Mutex<Option<Counts>>>,
    users: HashMap<String, User>,
    /// `client.userBoot` answers with a reply that does not decode.
    boot_undecodable: bool,
    /// When set, `client.userBoot` blocks its thread this long (not an async wait), so the
    /// core thread serves nothing meanwhile.
    boot_block: Option<Duration>,
    /// Told when `client.userBoot` starts.
    boot_entered: Option<std::sync::mpsc::Sender<()>>,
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
    /// `replies` calls that reached the gate (or would have).
    replies_started: Arc<AtomicUsize>,
    /// Pages `replies` answers with before `threads`, in call order after the gate.
    replies_once: Arc<Mutex<std::collections::VecDeque<HistoryPage>>>,
    /// Write calls as "method args", recorded before `write_gate`.
    writes: Arc<Mutex<Vec<String>>>,
    /// Write methods that fail with a Slack error.
    write_errors: Arc<Mutex<HashSet<&'static str>>>,
    /// When set, every write waits for a permit after it is recorded.
    write_gate: Option<Arc<Semaphore>>,
    /// When set, a write of this method tells the sender, then blocks its thread this long
    /// (not an async wait), so the core thread serves nothing meanwhile.
    write_block: Option<(&'static str, Duration, std::sync::mpsc::Sender<()>)>,
    posted: Arc<AtomicUsize>,
    /// `emoji.list` fails this many more times, then answers `emoji`.
    emoji_failures: Arc<AtomicUsize>,
    emoji: Vec<(String, slack_api::EmojiValue)>,
    /// `search` answers by (api query, page); a missing one is an empty page.
    search_pages: HashMap<(String, u32), slack_api::SearchPage>,
    /// `search` fails with a Slack error.
    search_fails: bool,
    /// `search` fails once for each of these "api query|page".
    search_fail_once: Arc<Mutex<HashSet<String>>>,
    /// `search` for this api query waits for a permit.
    search_gates: HashMap<String, Arc<Semaphore>>,
    /// `search` calls as "api query|page".
    search_calls: Arc<Mutex<Vec<String>>>,
    /// `search` calls answered.
    searches_done: Arc<AtomicUsize>,
    /// Whole histories by channel, oldest first: `history_range` and `conversation_history`
    /// answer from them as Slack would.
    full: HashMap<String, Vec<Message>>,
    /// `history_range` calls on `full` channels as "channel oldest latest inclusive limit".
    range_calls: Arc<Mutex<Vec<String>>>,
    /// `history_range` on `full` channels answers the `limit` closest to `latest` (or the
    /// newest) even when only `oldest` is set: the other order Slack may use.
    newest_first: bool,
    /// `history_range` fails for these channels.
    range_errors: HashSet<String>,
    /// Each `conversation_history` call takes the next entry, if any: it waits for the
    /// permit, then answers the page.
    history_queue: HistoryQueue,
    /// `conversation_history` calls answered from `history_queue`.
    history_done: Arc<AtomicUsize>,
}

/// What Slack's `conversations.history` gives for a range of `all` (oldest first): the
/// `limit` closest to `latest` when set, else closest to `oldest`; newest first.
/// `newest_first`: always the `limit` closest to `latest` (or the newest).
fn range_of(
    all: &[Message],
    oldest: Option<&str>,
    latest: Option<&str>,
    inclusive: bool,
    limit: u32,
    newest_first: bool,
) -> HistoryPage {
    let num = |ts: &str| ts.parse::<f64>().unwrap();
    let inside: Vec<&Message> = all
        .iter()
        .filter(|m| {
            let t = num(&m.ts);
            oldest.is_none_or(|o| t > num(o) || (inclusive && t == num(o)))
                && latest.is_none_or(|l| t < num(l) || (inclusive && t == num(l)))
        })
        .collect();
    let limit = limit as usize;
    let page: Vec<&Message> = if newest_first || latest.is_some() || oldest.is_none() {
        inside[inside.len().saturating_sub(limit)..].to_vec()
    } else {
        inside[..limit.min(inside.len())].to_vec()
    };
    HistoryPage {
        messages: page.into_iter().rev().cloned().collect(),
        has_more: inside.len() > limit,
        next_cursor: None,
    }
}

impl Fake {
    /// Whether the call fails is decided when it is recorded.
    async fn write(&self, method: &'static str, args: String) -> slack_api::Result<()> {
        let fail = self.write_errors.lock().unwrap().contains(method);
        self.writes.lock().unwrap().push(format!("{method} {args}"));
        if let Some((m, d, entered)) = &self.write_block
            && *m == method
        {
            let _ = entered.send(());
            std::thread::sleep(*d);
        }
        if let Some(g) = &self.write_gate {
            g.acquire().await.unwrap().forget();
        }
        if fail {
            return Err(slack_api::Error::Slack {
                code: "cant_do_that".into(),
            });
        }
        Ok(())
    }
}

/// The ts the fake gives the `n`th posted message (from 0).
fn posted_ts(n: usize) -> String {
    format!("{}.000100", 1_800_000_000 + n)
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
            AuthResult::Limited => Err(slack_api::Error::RateLimited {
                retry_after: Duration::from_secs(120),
            }),
        }
    }
    async fn user_boot(&self) -> slack_api::Result<UserBoot> {
        if let Some(tx) = &self.boot_entered {
            let _ = tx.send(());
        }
        if let Some(d) = self.boot_block {
            std::thread::sleep(d);
        }
        if self.boot_undecodable {
            let e = serde_json::from_str::<UserBoot>(r#"{"self":1}"#).unwrap_err();
            return Err(slack_api::Error::Decode(e));
        }
        Ok(self.boot.clone())
    }
    async fn emoji_list(&self) -> slack_api::Result<slack_api::EmojiList> {
        let failing = self
            .emoji_failures
            .try_update(Ordering::SeqCst, Ordering::SeqCst, |n| n.checked_sub(1))
            .is_ok();
        if failing {
            // No socket: a refused connect may return after the next sync.
            return Err(slack_api::Error::Slack {
                code: "fatal_error".into(),
            });
        }
        Ok(slack_api::EmojiList {
            emoji: self.emoji.iter().cloned().collect(),
        })
    }
    async fn counts(&self) -> slack_api::Result<Counts> {
        let now = self.counts_now.lock().unwrap().clone();
        Ok(now.unwrap_or_else(|| self.counts.clone()))
    }
    async fn history_range(
        &self,
        channel: &str,
        oldest: Option<&str>,
        latest: Option<&str>,
        inclusive: bool,
        limit: u32,
    ) -> slack_api::Result<HistoryPage> {
        if self.range_errors.contains(channel) {
            return Err(slack_api::Error::Slack {
                code: "internal_error".into(),
            });
        }
        if let Some(all) = self.full.get(channel) {
            self.range_calls.lock().unwrap().push(format!(
                "{channel} {} {} {inclusive} {limit}",
                oldest.unwrap_or("-"),
                latest.unwrap_or("-")
            ));
            return Ok(range_of(
                all,
                oldest,
                latest,
                inclusive,
                limit,
                self.newest_first,
            ));
        }
        assert!(oldest.is_none() && !inclusive, "older pages only");
        let latest = latest.unwrap();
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
        limit: u32,
        _cursor: Option<&str>,
    ) -> slack_api::Result<HistoryPage> {
        let queued = self.history_queue.lock().unwrap().pop_front();
        if let Some((gate, page)) = queued {
            gate.acquire().await.unwrap().forget();
            self.history_done.fetch_add(1, Ordering::SeqCst);
            return Ok(page);
        }
        if let Some(g) = &self.history_gate {
            g.acquire().await.unwrap().forget();
        }
        if let Some(all) = self.full.get(channel) {
            return Ok(range_of(all, None, None, false, limit, false));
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
        self.replies_started.fetch_add(1, Ordering::SeqCst);
        if let Some(g) = &self.replies_gate {
            g.acquire().await.unwrap().forget();
        }
        if let Some(page) = self.replies_once.lock().unwrap().pop_front() {
            return Ok(page);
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
    async fn post_message(
        &self,
        channel: &str,
        text: &str,
        thread_ts: Option<&str>,
        reply_broadcast: bool,
    ) -> slack_api::Result<Message> {
        let thread = thread_ts.unwrap_or("-");
        self.write(
            "post",
            format!("{channel} {thread} {reply_broadcast} {text}"),
        )
        .await?;
        let n = self.posted.fetch_add(1, Ordering::SeqCst);
        Ok(Message {
            thread_ts: thread_ts.map(Into::into),
            subtype: (thread_ts.is_some() && reply_broadcast).then(|| "thread_broadcast".into()),
            ..api_msg(&posted_ts(n), "U0", text)
        })
    }
    async fn update_message(&self, channel: &str, ts: &str, text: &str) -> slack_api::Result<()> {
        self.write("update", format!("{channel} {ts} {text}")).await
    }
    async fn delete_message(&self, channel: &str, ts: &str) -> slack_api::Result<()> {
        self.write("delete", format!("{channel} {ts}")).await
    }
    async fn mark(&self, channel: &str, ts: &str) -> slack_api::Result<()> {
        self.write("mark", format!("{channel} {ts}")).await
    }
    async fn add_reaction(&self, channel: &str, ts: &str, name: &str) -> slack_api::Result<()> {
        self.write("react", format!("{channel} {ts} {name}")).await
    }
    async fn remove_reaction(&self, channel: &str, ts: &str, name: &str) -> slack_api::Result<()> {
        self.write("unreact", format!("{channel} {ts} {name}"))
            .await
    }
    async fn search(&self, api_query: &str, page: u32) -> slack_api::Result<slack_api::SearchPage> {
        self.search_calls
            .lock()
            .unwrap()
            .push(format!("{api_query}|{page}"));
        if let Some(g) = self.search_gates.get(api_query) {
            g.acquire().await.unwrap().forget();
        }
        self.searches_done.fetch_add(1, Ordering::SeqCst);
        let once = self
            .search_fail_once
            .lock()
            .unwrap()
            .remove(&format!("{api_query}|{page}"));
        if self.search_fails || once {
            return Err(slack_api::Error::Slack {
                code: "internal_error".into(),
            });
        }
        let key = (api_query.to_string(), page);
        Ok(self
            .search_pages
            .get(&key)
            .cloned()
            .unwrap_or(slack_api::SearchPage {
                total: 0,
                page,
                pages: 0,
                matches: vec![],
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
        avatar_url: None,
        ..Default::default()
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
        files: None,
        ..Default::default()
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
            icon: None,
        },
        channels: vec![
            api_conv("C1", "general", ApiKind::Channel, None),
            api_conv("C2", "news", ApiKind::Channel, None),
        ],
        is_open: ims.iter().map(|c| c.id.clone()).collect(),
        muted: Default::default(),
        channel_sort: None,
        enterprise_id: None,
        notify_prefs: Default::default(),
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
        threads: Default::default(),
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
        boot_block: None,
        boot_entered: None,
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
        replies_started: Arc::default(),
        replies_once: Arc::default(),
        writes: Arc::default(),
        write_errors: Arc::default(),
        write_gate: None,
        write_block: None,
        posted: Arc::default(),
        emoji_failures: Arc::default(),
        emoji: vec![],
        search_pages: HashMap::new(),
        search_fails: false,
        search_fail_once: Arc::default(),
        search_gates: HashMap::new(),
        search_calls: Arc::default(),
        searches_done: Arc::default(),
        full: HashMap::new(),
        range_calls: Arc::default(),
        newest_first: false,
        range_errors: HashSet::new(),
        history_queue: Arc::default(),
        history_done: Arc::default(),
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
            icon_url: None,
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
    let core = Core::start_with(
        store,
        fake,
        chrono_tz::Europe::Brussels,
        MediaOptions::default(),
        move || {
            let _ = tx.lock().unwrap().send(());
        },
    );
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
        matches!(&v.status, Status::Error(m) if m == "Cannot reach Slack."),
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
        files: vec![],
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
        files: vec![],
        attachments: Vec::new(),
        blocks: Vec::new(),
        pinned_to: Vec::new(),
        rich_text: Vec::new(),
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
    // Member channels without the archived one, newest first: the fixture's
    // `channel_sort` is `recent`.
    assert_eq!(v.sort, Sort::Recent);
    assert_eq!(row_names(&v, 0), ["beta-private", "alpha"]);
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
            avatar_url: None,
            is_bot: false,
            deleted: false,
            ..Default::default()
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
    let core = Core::launch(dir.clone(), sessions, chrono_tz::UTC, None, move || {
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
    deleted: Arc<Mutex<Vec<String>>>,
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
    fn delete(&self, team_id: &str) -> slack_auth::Result<()> {
        self.deleted.lock().unwrap().push(team_id.into());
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

/// A file cache in its own temp dir, so a test can read it back over a second connection.
fn file_store(name: &str) -> (Store, std::path::PathBuf) {
    let path = temp_dir(name).join("cache.sqlite");
    (Store::open(&path).unwrap(), path)
}

fn launch(dir: &std::path::Path, sessions: ScriptedSessions) -> (Core, Receiver<()>) {
    let (tx, rx) = channel();
    let tx = Mutex::new(tx);
    let core = Core::launch(
        dir.to_path_buf(),
        sessions,
        chrono_tz::UTC,
        None,
        move || {
            let _ = tx.lock().unwrap().send(());
        },
    );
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
        deleted: Arc::default(),
    };
    let (core, rx) = launch(&dir, sessions);
    let v = wait_for(&core, &rx, |v| v.status != Status::Loading);
    // The store's name in the text differs per OS.
    assert!(
        matches!(&v.status, Status::Error(m) if m.starts_with("Could not read your saved Slack session")),
        "{:?}",
        v.status
    );
    let quit = std::time::Instant::now();
    core.flush_drafts();
    assert!(
        quit.elapsed() < Duration::from_millis(500),
        "quit does not wait on the Keychain"
    );

    core.send(Command::Refresh);
    let v = wait_for(&core, &rx, |v| v.status == Status::NoSession);
    assert_eq!(v.status, Status::NoSession);
    assert_eq!(calls.load(Ordering::SeqCst), 2, "retried the Keychain read");
    drop(core);
    let _ = std::fs::remove_dir_all(&dir);
}

/// "Sign out" on the Keychain error screen forgets the previewed team: its cache file and its
/// saved session. Nothing reads the Keychain again.
#[test]
fn launch_sign_out_while_keychain_unreadable_forgets_team() {
    let dir = temp_dir("keychain-fail-sign-out");
    cache_with(&dir, "T1", "C1", "general");
    let calls = Arc::new(AtomicUsize::new(0));
    let deleted: Arc<Mutex<Vec<String>>> = Arc::default();
    let sessions = ScriptedSessions {
        teams: vec!["T1".into()],
        loads: Mutex::new(vec![Err(slack_auth::Error::Keychain("denied".into()))]),
        gate: None,
        calls: calls.clone(),
        deleted: deleted.clone(),
    };
    let (core, rx) = launch(&dir, sessions);
    wait_for(&core, &rx, |v| matches!(v.status, Status::Error(_)));
    core.send(Command::SignOut);
    wait_for(&core, &rx, |v| {
        v.status == Status::SignedOut { by_user: true }
    });
    assert_eq!(*deleted.lock().unwrap(), ["T1"]);
    assert!(!dir.join("cache-T1.sqlite").exists(), "cache file deleted");
    assert_eq!(calls.load(Ordering::SeqCst), 1, "no second Keychain read");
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
        deleted: Arc::default(),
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
        None,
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

/// A session store whose clones share state. `secrets` holds the teams with a saved session.
/// Records the thread of each `load`, and each `delete`.
#[derive(Clone, Default)]
struct FakeSessions {
    teams: Arc<Mutex<Vec<String>>>,
    secrets: Arc<Mutex<HashMap<String, slack_auth::StoredSession>>>,
    loads: Arc<Mutex<Vec<(String, std::thread::ThreadId)>>>,
    deleted: Arc<Mutex<Vec<String>>>,
}

impl FakeSessions {
    /// Lists `teams`; those in `with_secret` have a session aimed at a closed local port, so
    /// sync fails at once and never reaches the network.
    fn new(teams: &[&str], with_secret: &[&str]) -> Self {
        let f = FakeSessions::default();
        *f.teams.lock().unwrap() = teams.iter().map(|t| t.to_string()).collect();
        for t in with_secret {
            f.secrets.lock().unwrap().insert(
                t.to_string(),
                slack_auth::StoredSession {
                    team_id: t.to_string(),
                    team_name: format!("Team {t}"),
                    team_url: "http://127.0.0.1:1/".parse().unwrap(),
                    token: secrecy::SecretString::from("t"),
                    d_cookie: secrecy::SecretString::from("d"),
                },
            );
        }
        f
    }
}

impl slack_auth::SessionStore for FakeSessions {
    fn save(&self, _: &slack_auth::StoredSession) -> slack_auth::Result<()> {
        Ok(())
    }
    fn team_ids(&self) -> slack_auth::Result<Vec<String>> {
        Ok(self.teams.lock().unwrap().clone())
    }
    fn load_all(&self) -> slack_auth::Result<Vec<slack_auth::StoredSession>> {
        panic!("a core reads only its own team's secret");
    }
    fn load(&self, team_id: &str) -> slack_auth::Result<Option<slack_auth::StoredSession>> {
        let at = (team_id.to_string(), std::thread::current().id());
        self.loads.lock().unwrap().push(at);
        Ok(self.secrets.lock().unwrap().get(team_id).cloned())
    }
    fn delete(&self, team_id: &str) -> slack_auth::Result<()> {
        self.deleted.lock().unwrap().push(team_id.into());
        self.teams.lock().unwrap().retain(|t| t != team_id);
        self.secrets.lock().unwrap().remove(team_id);
        Ok(())
    }
}

fn launch_all(dir: &std::path::Path, sessions: FakeSessions) -> (Vec<Core>, Receiver<()>) {
    let (tx, rx) = channel();
    let tx = Arc::new(Mutex::new(tx));
    let cores = Core::launch_all(
        dir.to_path_buf(),
        sessions,
        chrono_tz::UTC,
        None,
        move || {
            let _ = tx.lock().unwrap().send(());
        },
    );
    (cores, rx)
}

fn team_ids(cores: &[Core]) -> Vec<String> {
    cores.iter().map(|c| c.view().team_id.clone()).collect()
}

#[test]
fn launch_all_one_core_per_session_in_order() {
    let dir = temp_dir("launch-all");
    cache_with(&dir, "TA", "CA1", "alpha-room");
    cache_with(&dir, "TB", "CB1", "beta-room");
    let sessions = FakeSessions::new(&["TA", "TB"], &["TA", "TB"]);
    let (cores, rx) = launch_all(&dir, sessions.clone());
    assert_eq!(team_ids(&cores), ["TA", "TB"], "known before any read");
    for (core, room) in cores.iter().zip(["alpha-room", "beta-room"]) {
        let v = wait_for(core, &rx, |v| v.status != Status::Loading);
        assert_eq!(v.status, Status::Offline, "synced with its own session");
        assert_eq!(row_names(&v, 0), [room], "its own cache");
    }
    let mut loads = sessions.loads.lock().unwrap().clone();
    assert!(
        loads.iter().all(|(_, t)| *t != std::thread::current().id()),
        "secrets are read on the core threads"
    );
    loads.sort_by(|a, b| a.0.cmp(&b.0));
    let teams: Vec<_> = loads.iter().map(|l| l.0.as_str()).collect();
    assert_eq!(teams, ["TA", "TB"], "each core read its own team once");
    drop(cores);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn launch_all_team_without_secret_is_no_session() {
    let dir = temp_dir("launch-all-nosecret");
    let sessions = FakeSessions::new(&["TA", "TB"], &["TB"]);
    let (cores, rx) = launch_all(&dir, sessions.clone());
    let v = wait_for(&cores[0], &rx, |v| v.status != Status::Loading);
    assert_eq!(
        (v.status.clone(), v.team_id.as_str()),
        (Status::NoSession, "TA")
    );
    let v = wait_for(&cores[1], &rx, |v| v.status != Status::Loading);
    assert!(
        matches!(v.status, Status::Error(_)),
        "TB syncs: {:?}",
        v.status
    );
    // A team without a secret can still be signed out of, which drops its index entry.
    cores[0].send(Command::SignOut);
    wait_for(&cores[0], &rx, |v| {
        v.status == Status::SignedOut { by_user: true }
    });
    assert_eq!(*sessions.deleted.lock().unwrap(), ["TA"]);
    drop(cores);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn sign_out_deletes_session_and_cache_file() {
    let dir = temp_dir("sign-out");
    cache_with(&dir, "TA", "CA1", "alpha-room");
    let cache = dir.join("cache-TA.sqlite");
    let sidecars = [
        dir.join("cache-TA.sqlite-wal"),
        dir.join("cache-TA.sqlite-shm"),
    ];
    for s in &sidecars {
        std::fs::write(s, b"").unwrap();
    }
    cache_with(&dir, "TB", "CB1", "beta-room");
    let sessions = FakeSessions::new(&["TA", "TB"], &["TA", "TB"]);
    let (cores, rx) = launch_all(&dir, sessions.clone());
    wait_for(&cores[0], &rx, |v| v.status == Status::Offline);
    cores[0].send(Command::SignOut);
    let v = wait_for(&cores[0], &rx, |v| {
        v.status == Status::SignedOut { by_user: true }
    });
    assert!(!v.connecting_banner);
    assert!(!cache.exists(), "cache file deleted");
    for s in &sidecars {
        assert!(!s.exists(), "{} deleted", s.display());
    }
    assert_eq!(*sessions.deleted.lock().unwrap(), ["TA"]);
    assert_eq!(
        slack_auth::SessionStore::team_ids(&sessions).unwrap(),
        ["TB"]
    );
    assert!(dir.join("cache-TB.sqlite").exists(), "other workspace kept");
    // Later commands do nothing: the status stays.
    cores[0].send(Command::Refresh);
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(cores[0].view().status, Status::SignedOut { by_user: true });
    drop(cores);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn sign_out_deletes_team_media_only() {
    let dir = temp_dir("sign-out-media");
    cache_with(&dir, "TA", "CA1", "alpha-room");
    cache_with(&dir, "TB", "CB1", "beta-room");
    let (media_a, media_b) = (dir.join("media").join("TA"), dir.join("media").join("TB"));
    for m in [&media_a, &media_b] {
        std::fs::create_dir_all(m).unwrap();
        std::fs::write(m.join("0a1b"), b"img").unwrap();
    }
    let sessions = FakeSessions::new(&["TA", "TB"], &["TA", "TB"]);
    let (cores, rx) = launch_all(&dir, sessions.clone());
    wait_for(&cores[0], &rx, |v| v.status == Status::Offline);
    cores[0].send(Command::SignOut);
    wait_for(&cores[0], &rx, |v| {
        v.status == Status::SignedOut { by_user: true }
    });
    assert!(!media_a.exists(), "signed-out team's media deleted");
    assert!(
        media_b.join("0a1b").exists(),
        "other workspace's media kept"
    );
    drop(cores);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Earlier builds kept every team's media flat in `<data dir>/media/`: those files go once at
/// launch, the team folders stay.
#[test]
fn legacy_flat_media_removed_at_launch() {
    let dir = temp_dir("legacy-media");
    let media = dir.join("media");
    std::fs::create_dir_all(media.join("TA")).unwrap();
    std::fs::write(media.join("0a1b"), b"old").unwrap();
    std::fs::write(media.join("0a1c.part"), b"old").unwrap();
    std::fs::write(media.join("TA").join("0a1d"), b"new").unwrap();
    let sessions = FakeSessions::new(&["TA"], &[]);
    let (cores, _rx) = launch_all(&dir, sessions);
    assert!(!media.join("0a1b").exists(), "flat file deleted");
    assert!(!media.join("0a1c.part").exists(), "flat part file deleted");
    assert!(media.join("TA").join("0a1d").exists(), "team folder kept");
    drop(cores);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A sync still in flight at sign-out finishes later: its publish keeps the signed-out status.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn late_task_after_sign_out_does_not_republish() {
    let gate = Arc::new(Semaphore::new(0));
    let mut f = fake(AuthResult::Ok);
    f.auth_gate = Some(gate.clone());
    let publishes = Arc::new(AtomicUsize::new(0));
    let (tx, rx) = channel();
    let tx = Mutex::new(tx);
    let counted = publishes.clone();
    let core = Core::start_in_runtime(
        cached_store(),
        f,
        chrono_tz::UTC,
        MediaOptions::default(),
        move || {
            counted.fetch_add(1, Ordering::SeqCst);
            let _ = tx.lock().unwrap().send(());
        },
    );
    core.send(Command::SignOut);
    wait_for(&core, &rx, |v| {
        v.status == Status::SignedOut { by_user: true }
    });
    let before = publishes.load(Ordering::SeqCst);
    // The held sync goes on to boot and publishes.
    gate.add_permits(1);
    let deadline = Instant::now() + Duration::from_secs(10);
    while publishes.load(Ordering::SeqCst) == before {
        assert!(Instant::now() < deadline, "the late sync never published");
        let _ = rx.recv_timeout(Duration::from_millis(50));
    }
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(core.view().status, Status::SignedOut { by_user: true });
}

#[test]
fn sign_out_in_demo_touches_nothing_on_disk() {
    let dir = temp_dir("demo-sign-out");
    let (tx, rx) = channel();
    let tx = Mutex::new(tx);
    let core = Core::start(
        dir.clone(),
        Source::Demo {
            live: false,
            workspace: DemoWorkspace::Main,
        },
        chrono_tz::UTC,
        None,
        move || {
            let _ = tx.lock().unwrap().send(());
        },
    );
    core.send(Command::SignOut);
    let v = wait_for(&core, &rx, |v| {
        v.status == Status::SignedOut { by_user: true }
    });
    assert!(!v.sections.is_empty(), "memory only: the demo data stays");
    let files: Vec<_> = std::fs::read_dir(&dir).unwrap().collect();
    assert!(files.is_empty(), "{files:?}");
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

fn demo_core(workspace: DemoWorkspace) -> (Core, Receiver<()>) {
    let (tx, rx) = channel();
    let tx = Mutex::new(tx);
    let source = Source::Demo {
        live: false,
        workspace,
    };
    let core = Core::start(
        std::path::PathBuf::new(),
        source,
        chrono_tz::UTC,
        None,
        move || {
            let _ = tx.lock().unwrap().send(());
        },
    );
    (core, rx)
}

fn row_ids(v: &ViewState) -> HashSet<String> {
    v.sections
        .iter()
        .flat_map(|s| &s.rows)
        .map(|r| r.id.clone())
        .collect()
}

#[test]
fn second_demo_workspace_has_own_team_and_data() {
    let (main, _) = demo_core(DemoWorkspace::Main);
    let (second, _) = demo_core(DemoWorkspace::Second);
    let (m, v) = (main.view(), second.view());
    assert_eq!(v.status, Status::Ready);
    assert_eq!(v.team_id, "TDEMO2");
    assert_eq!(v.workspace_name, "Northwind Labs");
    assert_ne!(v.team_id, m.team_id);
    assert_ne!(v.workspace_name, m.workspace_name);
    assert!(row_ids(&v).is_disjoint(&row_ids(&m)));
    assert_eq!(v.channel_title, "#general");
    // Your own messages carry the second workspace's self user, not the main one's.
    let names: HashSet<&str> = v.messages.iter().map(|r| r.author.as_str()).collect();
    assert!(names.contains("Sam Rivera"), "{names:?}");
    assert!(!names.contains("You"), "{names:?}");
    assert!(v.last_own_ts.is_some());
    assert_eq!(
        v.rail_badge(),
        RailBadge {
            unread: true,
            mentions: 1
        }
    );
    assert_eq!(v.workspace_icon, Some(MediaKey("demo:team-TDEMO2".into())));
    assert_eq!(m.workspace_icon, Some(MediaKey("demo:team-TDEMO".into())));
}

#[test]
fn demo_workspaces_returns_main_then_second() {
    let cores = Core::demo_workspaces(false, chrono_tz::UTC, None, || {});
    let teams: Vec<String> = cores.iter().map(|c| c.view().team_id.clone()).collect();
    assert_eq!(teams, ["TDEMO", "TDEMO2"]);
    assert_eq!(cores[0].view().channel_title, "#firehose");
}

#[test]
fn demo_start_is_complete_and_selects_firehose() {
    let (tx, rx) = channel();
    let tx = Mutex::new(tx);
    let core = Core::start(
        std::env::temp_dir(),
        Source::Demo {
            live: false,
            workspace: DemoWorkspace::Main,
        },
        chrono_tz::Europe::Brussels,
        None,
        move || {
            let _ = tx.lock().unwrap().send(());
        },
    );
    let v = core.view();
    assert_eq!(v.status, Status::Ready);
    assert_eq!(v.channel_title, "#firehose");
    assert_eq!(v.messages.len(), 10_000);
    // The demo's sections are in the first view, not swapped in by the first sync.
    let layout: Vec<_> = v.sections.iter().map(|s| s.rows.len()).collect();
    // Channels: announcements, help-desk, releases and, from phase 7, #links. DMs: two more with
    // people who have a profile (T7b), last by recency.
    assert_eq!(layout, [3, 3, 4, 4], "Starred, Projects, Channels, DMs");
    let rows: Vec<_> = v.sections.iter().flat_map(|s| &s.rows).collect();
    let firehose = rows.iter().find(|r| r.name == "firehose").unwrap();
    assert_eq!(v.selected.as_deref(), Some(firehose.id.as_str()));
    let drafted: Vec<_> = rows.iter().filter(|r| r.has_draft).collect();
    assert_eq!(drafted.len(), 1, "one demo channel starts with a draft");
    assert_eq!(drafted[0].name, "general");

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
                Span::UserMention { id, name, .. } => {
                    k.user_known |= id != name;
                    k.user_unknown |= id == name;
                }
                Span::ChannelMention { id, name } => k.channel |= id != name,
                Span::Broadcast { .. } => {}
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

    let general = rows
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
        threads: Default::default(),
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
    let (store, path) = file_store("last-read-kept");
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
    let _ = std::fs::remove_dir_all(path.parent().unwrap());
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

fn start_demo() -> (Core, Receiver<()>) {
    let (tx, rx) = channel();
    let tx = Mutex::new(tx);
    let core = Core::start(
        std::env::temp_dir(),
        Source::Demo {
            live: false,
            workspace: DemoWorkspace::Main,
        },
        chrono_tz::Europe::Brussels,
        None,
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
fn demo_design_channel_has_images() {
    let (core, rx) = start_demo();
    let v = core.view();
    // Every DM row shows its person's avatar. Any section: the sync may have loaded Slack's.
    let dms: Vec<_> = v
        .sections
        .iter()
        .flat_map(|s| &s.rows)
        .filter(|r| r.kind == ChannelKind::Im)
        .collect();
    assert!(!dms.is_empty());
    for r in dms {
        let key = r.avatar.as_ref().expect("dm avatar");
        assert!(key.0.starts_with("demo:avatar-"), "{key:?}");
    }
    let design = demo_id(&v, "design");
    core.send(Command::OpenChannel(design.clone()));
    let v = wait_for(&core, &rx, |v| {
        v.selected.as_deref() == Some(&design) && !v.messages.is_empty()
    });
    assert!(v.messages.iter().all(|r| {
        r.avatar
            .as_ref()
            .is_some_and(|k| k.0.starts_with("demo:avatar-"))
    }));
    let images: Vec<_> = v
        .messages
        .iter()
        .flat_map(|r| &r.files)
        .filter_map(|f| f.preview.as_ref())
        .collect();
    let cards = v
        .messages
        .iter()
        .flat_map(|r| &r.files)
        .filter(|f| f.preview.is_none())
        .count();
    let n = v.messages.len();
    assert!(images.len() >= n / 3 - 1, "{} images in {n}", images.len());
    assert!(cards >= n / 10 - 1, "{cards} cards in {n}");
    let mut kinds: Vec<&str> = images.iter().map(|p| p.key.0.as_str()).collect();
    kinds.sort();
    kinds.dedup();
    assert_eq!(
        kinds,
        [
            "demo:image-landscape",
            "demo:image-portrait",
            "demo:image-square",
            "demo:image-wide"
        ]
    );
    for p in images {
        assert!(p.display_w <= 288 && p.display_h <= 288 && p.display_w.max(p.display_h) == 288);
    }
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
        assert_eq!(t.broadcast_target.as_deref(), Some("#general"));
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

// Writes and mark read (T3b).

const HELLO: &str = "1700000100.000100";
const MINE: &str = "1700000200.000100";

/// C1 with someone's "hello" and your own "mine" (with a 👍 from U1), both read.
fn writes_fake() -> Fake {
    let mut f = fake(AuthResult::Ok);
    let mut p = page(&[(HELLO, "U1", "hello"), (MINE, "U0", "mine")], false);
    // Newest first: `messages[1]` is "hello".
    p.messages[1].reactions = vec![slack_api::Reaction {
        name: "+1".into(),
        count: 1,
        users: vec!["U1".into()],
    }];
    f.history.insert("C1".into(), p);
    f
}

fn ready_on(store: Store, f: Fake, id: &str, n: usize) -> (Core, Receiver<()>) {
    let (core, rx) = start(store, f);
    wait_for(&core, &rx, |v| v.status == Status::Ready);
    open(&core, &rx, id, n);
    (core, rx)
}

fn send(channel: &str, text: &str) -> Command {
    Command::Send {
        channel: channel.into(),
        thread_ts: None,
        text: text.into(),
        broadcast: false,
    }
}

fn last_row(v: &ViewState) -> &MessageRow {
    v.messages.last().unwrap()
}

fn writes_of(f: &Fake) -> Arc<Mutex<Vec<String>>> {
    f.writes.clone()
}

/// Like [`settle`] without opening a channel, which would close a search: waits until the core
/// has been quiet for a moment.
fn settle_quiet(core: &Core, rx: &Receiver<()>) {
    core.send(Command::CloseThread);
    while rx.recv_timeout(Duration::from_millis(100)).is_ok() {}
}

/// Waits until every queued command ran: commands run in order, so once C2 shows the ones
/// before it were handled (their spawned work may still run).
fn settle(core: &Core, rx: &Receiver<()>) {
    core.send(Command::OpenChannel("C2".into()));
    wait_for(core, rx, |v| v.selected.as_deref() == Some("C2"));
}

#[test]
fn send_shows_pending_then_sent_row() {
    let gate = Arc::new(Semaphore::new(0));
    let mut f = writes_fake();
    f.write_gate = Some(gate.clone());
    let writes = writes_of(&f);
    let (core, rx) = ready_on(Store::open_in_memory().unwrap(), f, "C1", 2);

    core.send(send("C1", "  a < b & <@U1>  "));
    let v = wait_for(&core, &rx, |v| v.messages.len() == 3);
    let row = last_row(&v);
    assert_eq!(row.send_state, SendState::Pending);
    assert!(row.local_id.is_some());
    assert!(row.is_own);
    assert_eq!(
        v.last_own_ts.as_deref(),
        Some(MINE),
        "pending is not sent yet"
    );

    gate.add_permits(1);
    let v = wait_for(&core, &rx, |v| last_row(v).send_state == SendState::Sent);
    assert_eq!(v.messages.len(), 3);
    let row = last_row(&v);
    assert_eq!(row.ts, posted_ts(0));
    assert_eq!(row.local_id, None);
    assert_eq!(
        *writes.lock().unwrap(),
        ["post C1 - false a &lt; b &amp; <@U1>"]
    );
}

#[test]
fn send_failure_marks_failed_and_retry_resends() {
    let f = writes_fake();
    f.write_errors.lock().unwrap().insert("post");
    let errors = f.write_errors.clone();
    let writes = writes_of(&f);
    let (core, rx) = ready_on(Store::open_in_memory().unwrap(), f, "C1", 2);

    core.send(send("C1", "hi"));
    let v = wait_for(&core, &rx, |v| {
        v.messages.len() == 3 && last_row(v).send_state == SendState::Failed
    });
    assert_eq!(
        v.status,
        Status::Ready,
        "a failed send shows on its row only"
    );
    let id = last_row(&v).local_id.unwrap();

    errors.lock().unwrap().clear();
    core.send(Command::RetrySend { local_id: id });
    let v = wait_for(&core, &rx, |v| last_row(v).send_state == SendState::Sent);
    assert_eq!(v.messages.len(), 3);
    assert_eq!(last_row(&v).ts, posted_ts(0));
    assert_eq!(writes.lock().unwrap().len(), 2);
}

#[test]
fn discard_failed_removes_row() {
    let f = writes_fake();
    f.write_errors.lock().unwrap().insert("post");
    let (core, rx) = ready_on(Store::open_in_memory().unwrap(), f, "C1", 2);
    core.send(send("C1", "hi"));
    let v = wait_for(&core, &rx, |v| last_row(v).send_state == SendState::Failed);
    let id = last_row(&v).local_id.unwrap();
    core.send(Command::DiscardFailed { local_id: id });
    let v = wait_for(&core, &rx, |v| v.messages.len() == 2);
    assert_eq!(texts(&v), ["hello", "mine"]);
}

#[test]
fn blank_text_is_not_sent() {
    let f = writes_fake();
    let writes = writes_of(&f);
    let (core, rx) = ready_on(Store::open_in_memory().unwrap(), f, "C1", 2);
    core.send(send("C1", " \n\t "));
    core.send(send("C404", "not in the sidebar"));
    settle(&core, &rx);
    assert!(writes.lock().unwrap().is_empty());
    assert!(core.view().messages.iter().all(|r| r.local_id.is_none()));
}

#[test]
fn thread_reply_with_broadcast_passes_reply_broadcast() {
    let gate = Arc::new(Semaphore::new(0));
    let mut f = writes_fake();
    f.write_gate = Some(gate.clone());
    f.threads.insert(
        HELLO.into(),
        vec![thread_page(
            HELLO,
            &[("1700000150.000100", "U2", "one")],
            None,
        )],
    );
    let writes = writes_of(&f);
    let (core, rx) = ready_on(Store::open_in_memory().unwrap(), f, "C1", 2);
    core.send(Command::OpenThread {
        channel: "C1".into(),
        ts: HELLO.into(),
    });
    wait_for(&core, &rx, |v| {
        v.thread.as_ref().is_some_and(|t| t.rows.len() == 2)
    });

    core.send(Command::Send {
        channel: "C1".into(),
        thread_ts: Some(HELLO.into()),
        text: "reply".into(),
        broadcast: true,
    });
    let v = wait_for(&core, &rx, |v| {
        v.thread.as_ref().is_some_and(|t| t.rows.len() == 3)
    });
    let t = v.thread.as_ref().unwrap();
    assert_eq!(t.rows[2].send_state, SendState::Pending);
    assert_eq!(
        v.messages.len(),
        2,
        "pending replies show in the thread only"
    );

    gate.add_permits(1);
    let v = wait_for(&core, &rx, |v| {
        v.thread
            .as_ref()
            .is_some_and(|t| t.rows[2].send_state == SendState::Sent)
    });
    assert_eq!(
        *writes.lock().unwrap(),
        [format!("post C1 {HELLO} true reply")]
    );
    let t = v.thread.as_ref().unwrap();
    assert_eq!(t.rows[2].ts, posted_ts(0));
    assert_eq!(t.last_own_ts, Some(posted_ts(0)));
    // The broadcast also shows in the channel.
    assert_eq!(v.messages.len(), 3);
    assert!(last_row(&v).broadcast);
}

#[test]
fn edit_updates_row_and_reverts_on_error() {
    let gate = Arc::new(Semaphore::new(0));
    let mut f = writes_fake();
    f.write_gate = Some(gate.clone());
    let writes = writes_of(&f);
    let errors = f.write_errors.clone();
    let (core, rx) = ready_on(Store::open_in_memory().unwrap(), f, "C1", 2);

    let edit = |text: &str| Command::Edit {
        channel: "C1".into(),
        ts: MINE.into(),
        text: text.into(),
    };
    core.send(edit("fixed & done"));
    let v = wait_for(&core, &rx, |v| v.messages[1].edited);
    assert_eq!(texts(&v)[1], "fixed & done");
    gate.add_permits(1);
    wait_for(&core, &rx, |_| writes.lock().unwrap().len() == 1);
    assert_eq!(
        writes.lock().unwrap()[0],
        format!("update C1 {MINE} fixed &amp; done")
    );

    errors.lock().unwrap().insert("update");
    core.send(edit("again"));
    wait_for(&core, &rx, |v| texts(v)[1] == "again");
    gate.add_permits(1);
    let v = wait_for(&core, &rx, |v| texts(v)[1] == "fixed & done");
    assert!(v.messages[1].edited);
    assert!(matches!(v.status, Status::Error(_)), "{:?}", v.status);
}

#[test]
fn delete_removes_row_and_restores_on_error() {
    let gate = Arc::new(Semaphore::new(0));
    let mut f = writes_fake();
    f.write_gate = Some(gate.clone());
    f.write_errors.lock().unwrap().insert("delete");
    let (core, rx) = ready_on(Store::open_in_memory().unwrap(), f, "C1", 2);
    core.send(Command::Delete {
        channel: "C1".into(),
        ts: HELLO.into(),
    });
    let v = wait_for(&core, &rx, |v| v.messages.len() == 1);
    assert_eq!(texts(&v), ["mine"]);
    gate.add_permits(1);
    let v = wait_for(&core, &rx, |v| v.messages.len() == 2);
    assert_eq!(texts(&v), ["hello", "mine"]);
    assert_eq!(v.messages[0].reactions.len(), 1);
    assert!(matches!(v.status, Status::Error(_)), "{:?}", v.status);
}

#[test]
fn delete_writes_store_only_after_success() {
    let (store, path) = file_store("delete-store");
    let gate = Arc::new(Semaphore::new(0));
    let mut f = writes_fake();
    f.write_gate = Some(gate.clone());
    let writes = writes_of(&f);
    let (core, rx) = ready_on(store, f, "C1", 2);
    let cached = || -> Vec<String> {
        let store = Store::open(&path).unwrap();
        let msgs = store.latest_messages("C1", 10).unwrap();
        msgs.into_iter().map(|m| m.ts).collect()
    };
    assert_eq!(cached(), [HELLO, MINE]);

    core.send(Command::Delete {
        channel: "C1".into(),
        ts: MINE.into(),
    });
    wait_for(&core, &rx, |v| v.messages.len() == 1);
    // The call is recorded after the publish that hid the row: no publish follows it.
    let deadline = Instant::now() + Duration::from_secs(10);
    while writes.lock().unwrap().is_empty() {
        assert!(Instant::now() < deadline, "delete never called");
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(
        cached(),
        [HELLO, MINE],
        "not stored while Slack has not confirmed"
    );

    gate.add_permits(1);
    let deadline = Instant::now() + Duration::from_secs(10);
    while cached().len() == 2 {
        let left = deadline.saturating_duration_since(Instant::now());
        rx.recv_timeout(left).expect("the delete is stored");
    }
    assert_eq!(cached(), [HELLO]);
    drop(core);
    let _ = std::fs::remove_dir_all(path.parent().unwrap());
}

#[test]
fn toggle_reaction_adds_then_removes_own() {
    let f = writes_fake();
    let writes = writes_of(&f);
    let (core, rx) = ready_on(Store::open_in_memory().unwrap(), f, "C1", 2);
    let toggle = |name: &str| Command::ToggleReaction {
        channel: "C1".into(),
        ts: HELLO.into(),
        name: name.into(),
    };
    let pills = |v: &ViewState| -> Vec<(String, u32, bool)> {
        v.messages[0]
            .reactions
            .iter()
            .map(|r| (r.emoji.name.clone(), r.count, r.mine))
            .collect()
    };

    core.send(toggle("+1"));
    let v = wait_for(&core, &rx, |v| v.messages[0].reactions[0].count == 2);
    assert_eq!(pills(&v), [("+1".to_string(), 2, true)]);
    core.send(toggle("tada"));
    let v = wait_for(&core, &rx, |v| v.messages[0].reactions.len() == 2);
    assert_eq!(pills(&v)[1], ("tada".to_string(), 1, true));

    core.send(toggle("+1"));
    core.send(toggle("tada"));
    let v = wait_for(&core, &rx, |v| v.messages[0].reactions.len() == 1);
    assert_eq!(pills(&v), [("+1".to_string(), 1, false)]);
    wait_for(&core, &rx, |_| writes.lock().unwrap().len() == 4);
    let mut w = writes.lock().unwrap().clone();
    w.sort();
    assert_eq!(
        w,
        [
            format!("react C1 {HELLO} +1"),
            format!("react C1 {HELLO} tada"),
            format!("unreact C1 {HELLO} +1"),
            format!("unreact C1 {HELLO} tada"),
        ]
    );
}

fn c2_row(v: &ViewState) -> ChannelRow {
    v.sections[0]
        .rows
        .iter()
        .find(|r| r.id == "C2")
        .unwrap()
        .clone()
}

#[test]
fn mark_read_marks_latest_and_clears_unread() {
    let (store, path) = file_store("mark-read");
    let mut f = writes_fake();
    // C2 is unread with 2 mentions (see `fake`).
    f.history.insert(
        "C2".into(),
        page(
            &[
                ("1700000400.000100", "U1", "a"),
                ("1700000500.000100", "U2", "b"),
            ],
            false,
        ),
    );
    let writes = writes_of(&f);
    let (core, rx) = ready_on(store, f, "C2", 2);
    let row = c2_row(&core.view());
    assert!(row.unread);
    assert_eq!(row.mentions, 2);

    core.send(Command::MarkRead {
        channel: "C2".into(),
    });
    let v = wait_for(&core, &rx, |v| !c2_row(v).unread);
    assert_eq!(c2_row(&v).mentions, 0);
    let deadline = Instant::now() + Duration::from_secs(10);
    let stored = || {
        Store::open(&path)
            .unwrap()
            .conversations()
            .unwrap()
            .into_iter()
            .find(|c| c.id == "C2")
            .unwrap()
    };
    while stored().last_read.is_none() {
        let left = deadline.saturating_duration_since(Instant::now());
        rx.recv_timeout(left).expect("the cursor is stored");
    }
    let c = stored();
    assert_eq!(c.last_read.as_deref(), Some("1700000500.000100"));
    assert!(!c.unread);
    assert_eq!(c.mentions, 0);
    assert_eq!(*writes.lock().unwrap(), ["mark C2 1700000500.000100"]);

    // Already read: Esc again sends nothing.
    core.send(Command::MarkRead {
        channel: "C2".into(),
    });
    core.send(Command::OpenChannel("C1".into()));
    wait_for(&core, &rx, |v| v.selected.as_deref() == Some("C1"));
    assert_eq!(writes.lock().unwrap().len(), 1);
    drop(core);
    let _ = std::fs::remove_dir_all(path.parent().unwrap());
}

#[test]
fn last_own_ts_is_latest_own_sent_message() {
    let f = writes_fake();
    f.write_errors.lock().unwrap().insert("post");
    let errors = f.write_errors.clone();
    let (core, rx) = ready_on(Store::open_in_memory().unwrap(), f, "C1", 2);
    assert_eq!(core.view().last_own_ts.as_deref(), Some(MINE));
    core.send(send("C1", "lost"));
    let v = wait_for(&core, &rx, |v| last_row(v).send_state == SendState::Failed);
    assert_eq!(
        v.last_own_ts.as_deref(),
        Some(MINE),
        "a failed row is not editable"
    );
    errors.lock().unwrap().clear();
    core.send(send("C1", "kept"));
    let v = wait_for(&core, &rx, |v| {
        v.messages.len() == 4 && v.last_own_ts.as_deref() != Some(MINE)
    });
    assert_eq!(v.last_own_ts, Some(posted_ts(0)));
}

#[test]
fn failed_send_survives_channel_switch() {
    let f = writes_fake();
    f.write_errors.lock().unwrap().insert("post");
    let history_now = f.history_now.clone();
    let (core, rx) = ready_on(Store::open_in_memory().unwrap(), f, "C1", 2);
    core.send(send("C1", "only copy"));
    wait_for(&core, &rx, |v| last_row(v).send_state == SendState::Failed);
    open(&core, &rx, "C2", 0);
    // Meanwhile a new message came in: the refetch merges, the failed row stays last.
    history_now.lock().unwrap().insert(
        "C1".into(),
        page(
            &[
                (HELLO, "U1", "hello"),
                (MINE, "U0", "mine"),
                ("1700000300.000100", "U2", "new"),
            ],
            false,
        ),
    );
    core.send(Command::OpenChannel("C1".into()));
    let v = wait_for(&core, &rx, |v| {
        v.selected.as_deref() == Some("C1") && v.messages.len() == 4
    });
    assert_eq!(texts(&v), ["hello", "mine", "new", "only copy"]);
    assert_eq!(last_row(&v).send_state, SendState::Failed);
}

#[test]
fn switching_channel_closes_thread() {
    let mut f = writes_fake();
    f.threads
        .insert(HELLO.into(), vec![thread_page(HELLO, &[], None)]);
    let (core, rx) = ready_on(Store::open_in_memory().unwrap(), f, "C1", 2);
    core.send(Command::OpenThread {
        channel: "C1".into(),
        ts: HELLO.into(),
    });
    wait_for(&core, &rx, |v| v.thread.is_some());
    // Opening the same conversation again keeps it.
    core.send(Command::OpenChannel("C1".into()));
    core.send(Command::OpenChannel("C2".into()));
    let v = wait_for(&core, &rx, |v| v.selected.as_deref() == Some("C2"));
    assert!(v.thread.is_none());
}

#[test]
fn demo_writes_apply_locally() {
    let (core, rx) = start_demo();
    let general = demo_id(&core.view(), "general");
    let random = demo_id(&core.view(), "random");
    core.send(Command::OpenChannel(general.clone()));
    let v = wait_for(&core, &rx, |v| {
        v.selected.as_deref() == Some(&general) && !v.messages.is_empty()
    });
    let n = v.messages.len();

    core.send(send(&general, "hello demo"));
    let v = wait_for(&core, &rx, |v| {
        v.messages.len() == n + 1 && last_row(v).send_state == SendState::Sent
    });
    let ts = last_row(&v).ts.clone();
    assert!(last_row(&v).is_own);
    core.send(Command::Edit {
        channel: general.clone(),
        ts: ts.clone(),
        text: "edited demo".into(),
    });
    core.send(Command::ToggleReaction {
        channel: general.clone(),
        ts: ts.clone(),
        name: "tada".into(),
    });
    core.send(Command::MarkRead {
        channel: random.clone(),
    });
    let unread = |v: &ViewState, id: &str| {
        v.sections
            .iter()
            .flat_map(|s| &s.rows)
            .any(|r| r.id == id && r.unread)
    };
    wait_for(&core, &rx, |v| !unread(v, &random));

    // Reopening refetches from the demo source: the writes are in it.
    core.send(Command::OpenChannel(random.clone()));
    wait_for(&core, &rx, |v| v.selected.as_deref() == Some(&random));
    core.send(Command::OpenChannel(general.clone()));
    let v = wait_for(&core, &rx, |v| {
        v.selected.as_deref() == Some(&general) && v.messages.last().is_some_and(|r| r.ts == ts)
    });
    let row = last_row(&v);
    assert!(row.edited);
    assert_eq!(row.reactions.len(), 1);
    assert!(row.reactions[0].mine);

    let n = v.messages.len();
    core.send(Command::Delete {
        channel: general.clone(),
        ts: ts.clone(),
    });
    let v = wait_for(&core, &rx, |v| v.messages.len() == n - 1);
    assert!(v.messages.iter().all(|r| r.ts != ts));
}

// Paused tokio time: the core runs on the test's runtime.

fn start_here(store: Store, f: Fake) -> (Core, Arc<tokio::sync::Notify>) {
    let n = Arc::new(tokio::sync::Notify::new());
    let notify = n.clone();
    let core = Core::start_in_runtime(
        store,
        f,
        chrono_tz::Europe::Brussels,
        MediaOptions::default(),
        move || notify.notify_one(),
    );
    (core, n)
}

async fn wait_until(
    core: &Core,
    n: &tokio::sync::Notify,
    pred: impl Fn(&ViewState) -> bool,
) -> Arc<ViewState> {
    let wait = async {
        loop {
            let v = core.view();
            if pred(&v) {
                return v;
            }
            n.notified().await;
        }
    };
    match tokio::time::timeout(Duration::from_secs(60), wait).await {
        Ok(v) => v,
        Err(_) => panic!("no matching publish; last view: {:?}", core.view()),
    }
}

fn c1_unread(v: &ViewState) -> bool {
    v.sections[0].rows.iter().any(|r| r.id == "C1" && r.unread)
}

#[tokio::test(start_paused = true)]
async fn viewed_latest_marks_once_after_delay() {
    let f = unread_fake("1700000100.000100");
    let writes = writes_of(&f);
    let history_now = f.history_now.clone();
    let (core, n) = start_here(Store::open_in_memory().unwrap(), f);
    wait_until(&core, &n, |v| v.status == Status::Ready).await;
    core.send(Command::OpenChannel("C1".into()));
    wait_until(&core, &n, |v| v.messages.len() == 3).await;
    assert!(c1_unread(&core.view()));

    let viewed = || Command::ViewedLatest {
        channel: "C1".into(),
    };
    let ms = |n| tokio::time::sleep(Duration::from_millis(n));
    core.send(viewed());
    ms(500).await;
    core.send(viewed());
    ms(400).await;
    assert!(writes.lock().unwrap().is_empty(), "not before 1 s");
    ms(200).await;
    assert_eq!(*writes.lock().unwrap(), ["mark C1 1700000300.000100"]);
    assert!(!c1_unread(&core.view()));

    // Once per latest ts.
    core.send(viewed());
    ms(2000).await;
    assert_eq!(writes.lock().unwrap().len(), 1);

    // A newer message is marked again after its own delay.
    history_now.lock().unwrap().insert(
        "C1".into(),
        page(
            &[
                ("1700000100.000100", "U1", "read"),
                ("1700000200.000100", "U2", "new"),
                ("1700000300.000100", "U1", "newer"),
                ("1700000400.000100", "U2", "newest"),
            ],
            false,
        ),
    );
    core.send(Command::Refresh);
    wait_until(&core, &n, |v| v.messages.len() == 4).await;
    core.send(viewed());
    ms(900).await;
    assert_eq!(writes.lock().unwrap().len(), 1);
    ms(200).await;
    assert_eq!(writes.lock().unwrap()[1], "mark C1 1700000400.000100");
}

#[tokio::test(start_paused = true)]
async fn viewed_latest_skips_when_already_read() {
    let f = unread_fake("1700000300.000100");
    let writes = writes_of(&f);
    let (core, n) = start_here(Store::open_in_memory().unwrap(), f);
    wait_until(&core, &n, |v| v.status == Status::Ready).await;
    core.send(Command::OpenChannel("C1".into()));
    wait_until(&core, &n, |v| v.messages.len() == 3).await;
    core.send(Command::ViewedLatest {
        channel: "C1".into(),
    });
    // Another conversation than the open one is never marked by viewing.
    core.send(Command::ViewedLatest {
        channel: "C2".into(),
    });
    tokio::time::sleep(Duration::from_secs(5)).await;
    assert!(writes.lock().unwrap().is_empty());
}

#[test]
fn toggle_reaction_reverts_on_error() {
    let gate = Arc::new(Semaphore::new(0));
    let mut f = writes_fake();
    f.write_gate = Some(gate.clone());
    let errors = f.write_errors.clone();
    let (core, rx) = ready_on(Store::open_in_memory().unwrap(), f, "C1", 2);
    let pills = |v: &ViewState| -> Vec<(String, u32, bool)> {
        v.messages[0]
            .reactions
            .iter()
            .map(|r| (r.emoji.name.clone(), r.count, r.mine))
            .collect()
    };
    let toggle = |name: &str| {
        core.send(Command::ToggleReaction {
            channel: "C1".into(),
            ts: HELLO.into(),
            name: name.into(),
        })
    };
    toggle("+1");
    gate.add_permits(1);
    wait_for(&core, &rx, |v| pills(v) == [("+1".to_string(), 2, true)]);

    // Two toggles in flight: taking back +1 fails, adding tada succeeds. Whatever order they
    // finish in, the failure undoes only its own toggle.
    errors.lock().unwrap().insert("unreact");
    toggle("+1");
    toggle("tada");
    wait_for(&core, &rx, |v| {
        pills(v) == [("+1".to_string(), 1, false), ("tada".to_string(), 1, true)]
    });
    gate.add_permits(2);
    let v = wait_for(&core, &rx, |v| matches!(v.status, Status::Error(_)));
    assert_eq!(
        pills(&v),
        [("+1".to_string(), 2, true), ("tada".to_string(), 1, true)]
    );
}

#[test]
fn mark_read_error_toasts() {
    let gate = Arc::new(Semaphore::new(0));
    let mut f = writes_fake();
    f.write_gate = Some(gate.clone());
    f.write_errors.lock().unwrap().insert("mark");
    f.history.insert(
        "C2".into(),
        page(&[("1700000500.000100", "U2", "b")], false),
    );
    let (core, rx) = ready_on(Store::open_in_memory().unwrap(), f, "C2", 1);
    core.send(Command::MarkRead {
        channel: "C2".into(),
    });
    wait_for(&core, &rx, |v| !c2_row(v).unread);
    gate.add_permits(1);
    // Shown as marked until the next server value; the failure is a toast.
    let v = wait_for(&core, &rx, |v| v.toast.is_some());
    assert_eq!(v.toast.as_ref().unwrap().text, "Could not mark as read.");
    assert!(!c2_row(&v).unread);
    assert!(!matches!(v.status, Status::Error(_)), "{:?}", v.status);
}

// Drafts and recents (T5a).

fn stored_drafts(path: &std::path::Path) -> Vec<(String, String)> {
    Store::open(path).unwrap().drafts().unwrap()
}

fn save_draft(key: &str, text: &str) -> Command {
    Command::SaveDraft {
        key: key.into(),
        text: text.into(),
    }
}

fn pair(a: &str, b: &str) -> (String, String) {
    (a.into(), b.into())
}

#[test]
fn drafts_load_on_start() {
    let store = cached_store();
    // Stored keys are the on-disk format: `composer_key` must keep finding them.
    store.save_draft("C1", "channel words", 1).unwrap();
    store
        .save_draft(&format!("C1:{HELLO}"), "thread words", 2)
        .unwrap();
    let thread = composer_key("C1", Some(HELLO));
    let (core, _rx) = start(store, fake(AuthResult::Ok));
    let v = core.view();
    assert_eq!(
        v.drafts.get("C1").map(String::as_str),
        Some("channel words")
    );
    assert_eq!(
        v.drafts.get(&thread).map(String::as_str),
        Some("thread words")
    );
    let c1 = v.sections[0].rows.iter().find(|r| r.id == "C1").unwrap();
    assert!(c1.has_draft);
}

#[test]
fn thread_draft_gives_no_row_marker() {
    let store = cached_store();
    store
        .save_draft(&composer_key("C1", Some(HELLO)), "reply", 1)
        .unwrap();
    let (core, _rx) = start(store, fake(AuthResult::Ok));
    assert!(core.view().sections[0].rows.iter().all(|r| !r.has_draft));
}

#[test]
fn flush_drafts_writes_pending() {
    let (store, path) = file_store("flush-drafts");
    let (core, rx) = start(store, fake(AuthResult::Ok));
    wait_for(&core, &rx, |v| v.status == Status::Ready);
    core.send(save_draft("C1", "not yet written"));
    core.flush_drafts();
    assert_eq!(stored_drafts(&path), [pair("C1", "not yet written")]);
    let v = wait_for(&core, &rx, |v| v.drafts.contains_key("C1"));
    assert!(
        v.sections[0]
            .rows
            .iter()
            .any(|r| r.id == "C1" && r.has_draft)
    );
}

#[test]
fn draft_empty_text_deletes() {
    let (store, path) = file_store("draft-empty");
    store.save_draft("C2", "keep", 1).unwrap();
    let (core, rx) = start(store, fake(AuthResult::Ok));
    // The first sync done: a flush then never waits on it past its 1 s bound (it did once on
    // the Windows CI runner).
    wait_for(&core, &rx, |v| v.status == Status::Ready);
    core.send(save_draft("C1", "words"));
    core.flush_drafts();
    assert_eq!(
        stored_drafts(&path),
        [pair("C1", "words"), pair("C2", "keep")]
    );
    core.send(save_draft("C1", " \n\t "));
    core.flush_drafts();
    assert_eq!(stored_drafts(&path), [pair("C2", "keep")]);
    let v = wait_for(&core, &rx, |v| !v.drafts.contains_key("C1"));
    assert_eq!(v.drafts.len(), 1);
}

#[tokio::test(start_paused = true)]
async fn draft_save_debounced() {
    let (store, path) = file_store("draft-debounce");
    let core = Core::start_in_runtime(
        store,
        fake(AuthResult::Ok),
        chrono_tz::UTC,
        MediaOptions::default(),
        || {},
    );
    let ms = |n| tokio::time::sleep(Duration::from_millis(n));
    core.send(save_draft("C1", "a"));
    ms(300).await;
    core.send(save_draft("C1", "ab"));
    ms(300).await;
    assert!(
        stored_drafts(&path).is_empty(),
        "each edit restarts the wait"
    );
    ms(150).await;
    assert_eq!(stored_drafts(&path), [pair("C1", "ab")]);
    assert_eq!(core.view().drafts.get("C1").map(String::as_str), Some("ab"));
}

#[test]
fn draft_deleted_after_send() {
    let (store, path) = file_store("draft-sent");
    let thread = composer_key("C1", Some(HELLO));
    store.save_draft("C1", "mine too", 1).unwrap();
    store.save_draft(&thread, "reply", 1).unwrap();
    store.save_draft("C2", "other", 1).unwrap();
    let f = writes_fake();
    f.write_errors.lock().unwrap().insert("post");
    let errors = f.write_errors.clone();
    let (core, rx) = ready_on(store, f, "C1", 2);

    // A failed send keeps the draft.
    core.send(send("C1", "mine too"));
    wait_for(&core, &rx, |v| last_row(v).send_state == SendState::Failed);
    core.flush_drafts();
    assert_eq!(stored_drafts(&path).len(), 3);

    errors.lock().unwrap().clear();
    let local_id = last_row(&core.view()).local_id.unwrap();
    core.send(Command::RetrySend { local_id });
    wait_for(&core, &rx, |v| last_row(v).send_state == SendState::Sent);
    core.send(Command::Send {
        channel: "C1".into(),
        thread_ts: Some(HELLO.into()),
        text: "reply".into(),
        broadcast: false,
    });
    let v = wait_for(&core, &rx, |v| v.drafts.len() == 1);
    assert_eq!(v.drafts.get("C2").map(String::as_str), Some("other"));
    assert_eq!(stored_drafts(&path), [pair("C2", "other")]);
}

#[test]
fn draft_typed_while_sending_stays() {
    let gate = Arc::new(Semaphore::new(0));
    let (store, path) = file_store("draft-typed-on");
    let mut f = writes_fake();
    f.write_gate = Some(gate.clone());
    let (core, rx) = ready_on(store, f, "C1", 2);
    core.send(send("C1", "first"));
    core.send(save_draft("C1", "second"));
    core.flush_drafts();
    gate.add_permits(1);
    wait_for(&core, &rx, |v| last_row(v).send_state == SendState::Sent);
    core.flush_drafts();
    assert_eq!(stored_drafts(&path), [pair("C1", "second")]);
}

#[test]
fn recents_ordered_by_open() {
    let (store, path) = file_store("recents");
    let (core, rx) = start(store, fake(AuthResult::Ok));
    wait_for(&core, &rx, |v| v.status == Status::Ready);
    for id in ["C1", "C2", "D1", "C1"] {
        core.send(Command::OpenChannel(id.into()));
        wait_for(&core, &rx, |v| v.selected.as_deref() == Some(id));
    }
    let v = wait_for(&core, &rx, |v| v.recents.len() == 3);
    assert_eq!(v.recents, ["C1", "D1", "C2"]);
    assert_eq!(
        Store::open(&path).unwrap().recents().unwrap(),
        ["C1", "D1", "C2"]
    );
    drop(core);
    let (core, _rx) = start(Store::open(&path).unwrap(), fake(AuthResult::Ok));
    assert_eq!(core.view().recents, ["C1", "D1", "C2"], "loaded at start");
}

#[test]
fn retry_keeps_newer_draft() {
    let (store, path) = file_store("retry-newer");
    let f = writes_fake();
    f.write_errors.lock().unwrap().insert("post");
    let errors = f.write_errors.clone();
    let (core, rx) = ready_on(store, f, "C1", 2);
    core.send(save_draft("C1", "A"));
    core.send(send("C1", "A"));
    wait_for(&core, &rx, |v| last_row(v).send_state == SendState::Failed);
    core.send(save_draft("C1", "B"));
    core.flush_drafts();
    errors.lock().unwrap().clear();
    let local_id = last_row(&core.view()).local_id.unwrap();
    core.send(Command::RetrySend { local_id });
    let v = wait_for(&core, &rx, |v| last_row(v).send_state == SendState::Sent);
    assert_eq!(v.drafts.get("C1").map(String::as_str), Some("B"));
    core.flush_drafts();
    assert_eq!(stored_drafts(&path), [pair("C1", "B")]);
}

#[test]
fn failed_draft_write_is_retried() {
    let (store, path) = file_store("draft-retry");
    // A second connection makes writes of C1's draft fail until the trigger goes.
    let block = rusqlite::Connection::open(&path).unwrap();
    block
        .execute_batch(
            "CREATE TRIGGER block BEFORE INSERT ON drafts WHEN NEW.key = 'C1'
             BEGIN SELECT RAISE(ABORT, 'blocked'); END;",
        )
        .unwrap();
    let (core, rx) = start(store, fake(AuthResult::Ok));
    wait_for(&core, &rx, |v| v.status == Status::Ready);
    core.send(save_draft("C1", "kept"));
    core.send(save_draft("C2", "other"));
    core.flush_drafts();
    assert_eq!(
        stored_drafts(&path),
        [pair("C2", "other")],
        "flush tries every key"
    );
    wait_for(&core, &rx, |v| matches!(v.status, Status::Error(_)));
    block.execute_batch("DROP TRIGGER block;").unwrap();
    core.flush_drafts();
    assert_eq!(
        stored_drafts(&path),
        [pair("C1", "kept"), pair("C2", "other")]
    );
}

// Drafts on quit while the core thread is busy (#19).

/// `launch_team` for "T1" in `dir`.
fn launch_team(
    dir: &std::path::Path,
    sessions: impl slack_auth::SessionStore + Send + 'static,
) -> (Core, Receiver<()>) {
    let (tx, rx) = channel();
    let tx = Mutex::new(tx);
    let core = Core::launch_team(
        dir.to_path_buf(),
        "T1".into(),
        sessions,
        chrono_tz::UTC,
        None,
        move || {
            let _ = tx.lock().unwrap().send(());
        },
    );
    (core, rx)
}

#[test]
fn flush_before_session_loaded_writes_draft() {
    let dir = temp_dir("flush-before-session");
    let (release, wait) = channel();
    let sessions = SlowSessions {
        teams: vec!["T1".into()],
        release: Mutex::new(wait),
    };
    let (core, _rx) = launch_team(&dir, sessions);
    core.send(save_draft("C1", "typed during the Keychain prompt"));
    core.flush_drafts();
    assert_eq!(
        stored_drafts(&dir.join("cache-T1.sqlite")),
        [pair("C1", "typed during the Keychain prompt")]
    );
    let _ = release.send(());
    drop(core);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn flush_while_core_thread_blocked_writes_draft() {
    let (store, path) = file_store("flush-thread-blocked");
    let mut f = fake(AuthResult::Ok);
    f.boot_block = Some(Duration::from_secs(3));
    let (entered, booting) = channel();
    f.boot_entered = Some(entered);
    let (core, _rx) = start(store, f);
    booting.recv_timeout(Duration::from_secs(5)).unwrap();
    core.send(save_draft("C1", "typed during a slow first sync"));
    let quit = Instant::now();
    core.flush_drafts();
    assert!(
        quit.elapsed() < Duration::from_millis(2500),
        "quit stays bounded"
    );
    assert_eq!(
        stored_drafts(&path),
        [pair("C1", "typed during a slow first sync")]
    );
    drop(core);
    let _ = std::fs::remove_dir_all(path.parent().unwrap());
}

#[test]
fn flush_while_core_thread_blocked_skips_posted_draft() {
    let (store, path) = file_store("flush-blocked-posted");
    let mut f = writes_fake();
    let (entered, blocking) = channel();
    f.write_block = Some(("react", Duration::from_millis(1500), entered));
    let (core, rx) = ready_on(store, f, "C1", 2);
    core.send(save_draft("C1", "hello"));
    // The app clears the composer on send without a `SaveDraft("")`.
    core.send(send("C1", "hello"));
    wait_for(&core, &rx, |v| {
        last_row(v).send_state == SendState::Sent && v.drafts.is_empty()
    });
    core.send(Command::ToggleReaction {
        channel: "C1".into(),
        ts: HELLO.into(),
        name: "tada".into(),
    });
    blocking.recv_timeout(Duration::from_secs(5)).unwrap();
    core.flush_drafts();
    assert_eq!(
        stored_drafts(&path),
        Vec::<(String, String)>::new(),
        "the posted draft is not written back"
    );
    drop(core);
    let _ = std::fs::remove_dir_all(path.parent().unwrap());
}

#[test]
fn draft_saved_while_keychain_unreadable() {
    let dir = temp_dir("draft-keychain-unreadable");
    let sessions = ScriptedSessions {
        teams: vec!["T1".into()],
        loads: Mutex::new(vec![Err(slack_auth::Error::Keychain("denied".into()))]),
        gate: None,
        calls: Arc::default(),
        deleted: Arc::default(),
    };
    let (core, rx) = launch_team(&dir, sessions);
    wait_for(&core, &rx, |v| matches!(v.status, Status::Error(_)));
    core.send(save_draft("C1", "typed on the error screen"));
    let quit = Instant::now();
    core.flush_drafts();
    assert!(
        quit.elapsed() < Duration::from_millis(500),
        "answered at once"
    );
    assert_eq!(
        stored_drafts(&dir.join("cache-T1.sqlite")),
        [pair("C1", "typed on the error screen")]
    );
    drop(core);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn flush_does_not_resurrect_sent_draft() {
    let dir = temp_dir("flush-no-resurrect");
    let cache = Store::open(&dir.join("cache-T1.sqlite")).unwrap();
    cache.save_draft("C1", "old", 1).unwrap();
    cache.save_draft("C2", "keep", 1).unwrap();
    drop(cache);
    let (release, wait) = channel();
    let sessions = SlowSessions {
        teams: vec!["T1".into()],
        release: Mutex::new(wait),
    };
    let (core, _rx) = launch_team(&dir, sessions);
    core.send(save_draft("C1", "new words"));
    core.send(save_draft("C1", ""));
    core.flush_drafts();
    assert_eq!(
        stored_drafts(&dir.join("cache-T1.sqlite")),
        [pair("C2", "keep")],
        "the cleared draft is deleted, not written back"
    );
    let _ = release.send(());
    drop(core);
    let _ = std::fs::remove_dir_all(&dir);
}

// Search.

/// One highlight range.
fn one(start: usize, end: usize) -> Vec<std::ops::Range<usize>> {
    std::iter::once(start..end).collect()
}

fn search_match(channel: &str, ts: &str, user: &str, text: &str) -> slack_api::SearchMatch {
    slack_api::SearchMatch {
        ts: ts.into(),
        channel_id: channel.into(),
        channel_name: Some("general".into()),
        is_im: false,
        is_mpim: false,
        user: Some(user.into()),
        username: None,
        text: text.into(),
        thread_ts: None,
    }
}

fn search_page(
    matches: Vec<slack_api::SearchMatch>,
    total: u32,
    page: u32,
) -> slack_api::SearchPage {
    slack_api::SearchPage {
        total,
        page,
        pages: total.div_ceil(20),
        matches,
    }
}

fn search(core: &Core, query: &str, page: u32) {
    core.send(Command::Search {
        query: query.into(),
        page,
    });
}

fn search_done(v: &ViewState, query: &str) -> bool {
    v.search
        .as_ref()
        .is_some_and(|s| s.query == query && s.status != SearchStatus::Loading)
}

fn ready(f: Fake) -> (Core, Receiver<()>) {
    let (core, rx) = start(cached_store(), f);
    wait_for(&core, &rx, |v| v.status == Status::Ready);
    (core, rx)
}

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
        channel_name: Some("secret".into()),
        ..search_match("C9", "1700000200.000100", "U1", "a \u{E000}deploy\u{E001}")
    };
    let group = slack_api::SearchMatch {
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
        search_done(v, "deploy") && v.search.as_ref().unwrap().rows[0].author == "Zed"
    });
    assert!(calls.lock().unwrap().contains(&"U7".to_string()));
    let s = v.search.as_ref().unwrap();
    assert_eq!(s.status, SearchStatus::Done);
    assert_eq!((s.total, s.has_more), (4, false));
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
    let s = v.search.as_ref().unwrap();
    assert_eq!(s.query, "new");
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
    let s = v.search.as_ref().unwrap();
    assert_eq!(
        s.status,
        SearchStatus::Error("Couldn't search. Try again.".into())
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
    let s = v.search.as_ref().unwrap();
    assert_eq!((s.rows.len(), s.total, s.has_more), (20, 25, true));

    search(&core, "x", 2);
    let v = wait_for(&core, &rx, |v| {
        search_done(v, "x") && v.search.as_ref().unwrap().rows.len() == 25
    });
    let s = v.search.as_ref().unwrap();
    assert!(!s.has_more);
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
            .is_some_and(|s| matches!(s.status, SearchStatus::Error(_)))
    });
    let s = v.search.as_ref().unwrap();
    assert_eq!((s.rows.len(), s.has_more), (20, true));

    // The next page request asks for page 2 again.
    search(&core, "x", 2);
    let v = wait_for(&core, &rx, |v| {
        v.search
            .as_ref()
            .is_some_and(|s| s.status == SearchStatus::Done && s.rows.len() == 25)
    });
    assert!(!v.search.as_ref().unwrap().has_more);
    assert_eq!(*calls.lock().unwrap(), ["x|1", "x|2", "x|2"]);
}

#[test]
fn search_from_name_resolves_to_user_id() {
    let f = fake(AuthResult::Ok);
    let calls = f.search_calls.clone();
    let (core, rx) = ready(f);
    search(&core, "hello from:@u3 in:@u4 -from:@nobody", 1);
    wait_for(&core, &rx, |v| {
        v.search
            .as_ref()
            .is_some_and(|s| s.status == SearchStatus::Done)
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
