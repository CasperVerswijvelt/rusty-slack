//! Shared fake Slack source and helpers for the sync tests. No network.

#![allow(dead_code)]

use slack_api::{
    AuthTest, Conversation, ConversationCounts, ConversationKind as ApiKind, Counts, HistoryPage,
    Message, Team, User, UserBoot,
};
use slack_core::*;
use slack_store::{ConversationKind, ConversationRecord, MessageRecord, Store, WorkspaceRecord};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::Semaphore;

#[derive(Clone, Copy)]
pub enum AuthResult {
    Ok,
    Revoked,
    Unreachable,
    /// Rate limited with a `Retry-After` beyond the client's cap (no retry).
    Limited,
}

/// Gated `conversation_history` answers, taken in call order.
pub type HistoryQueue = Arc<Mutex<std::collections::VecDeque<(Arc<Semaphore>, HistoryPage)>>>;

pub struct Fake {
    pub auth: Arc<Mutex<AuthResult>>,
    pub auth_url: String,
    /// API bases sync asked for, in order.
    pub api_bases: Arc<Mutex<Vec<String>>>,
    /// Channels whose history fails with this Slack error code.
    pub history_errors: HashMap<String, String>,
    pub boot: UserBoot,
    pub counts: Counts,
    pub history: HashMap<String, HistoryPage>,
    /// `history_range` answers by (channel, latest).
    pub older: HashMap<(String, String), HistoryPage>,
    /// `history_range` calls as "channel latest".
    pub older_calls: Arc<Mutex<Vec<String>>>,
    /// Pages here win over `history`.
    pub history_now: Arc<Mutex<HashMap<String, HistoryPage>>>,
    /// When set, `counts` answers this instead of `counts`.
    pub counts_now: Arc<Mutex<Option<Counts>>>,
    pub users: HashMap<String, User>,
    /// `client.userBoot` answers with a reply that does not decode.
    pub boot_undecodable: bool,
    /// When set, `client.userBoot` blocks its thread (not an async wait) until this hears
    /// from the test, so the core thread serves nothing meanwhile.
    pub boot_block: Option<std::sync::Mutex<std::sync::mpsc::Receiver<()>>>,
    /// Told when `client.userBoot` starts, and again when `boot_block` let it go.
    pub boot_entered: Option<std::sync::mpsc::Sender<()>>,
    /// When set, `auth_test` waits for a permit.
    pub auth_gate: Option<Arc<Semaphore>>,
    /// When set, `conversation_history` waits for a permit.
    pub history_gate: Option<Arc<Semaphore>>,
    /// When set, `history_range` waits for a permit, after it is recorded in `range_calls`.
    pub range_gate: Option<Arc<Semaphore>>,
    /// When set, `user_info` waits for a permit.
    pub user_gate: Option<Arc<Semaphore>>,
    pub user_calls: Arc<Mutex<Vec<String>>>,
    pub in_flight: Arc<AtomicUsize>,
    pub max_in_flight: Arc<AtomicUsize>,
    /// `conversations.replies` pages by thread ts; cursor "p<n>" asks for page n.
    pub threads: HashMap<String, Vec<HistoryPage>>,
    /// When set, every thread has more: as Slack pages a thread, the first page holds the
    /// newest `limit` replies (up to [`ENDLESS_NEWEST`]) and each cursor `limit` older ones.
    pub endless_threads: bool,
    /// `replies` calls as "channel ts cursor".
    pub replies_calls: Arc<Mutex<Vec<String>>>,
    /// When set, `replies` waits for a permit.
    pub replies_gate: Option<Arc<Semaphore>>,
    /// `replies` calls that reached the gate (or would have).
    pub replies_started: Arc<AtomicUsize>,
    /// Pages `replies` answers with before `threads`, in call order after the gate.
    pub replies_once: Arc<Mutex<std::collections::VecDeque<HistoryPage>>>,
    /// When set, `replies` fails with this Slack error code.
    pub replies_error: Option<String>,
    /// Each `conversation_info` call waits for a permit.
    pub info_gate: Option<Arc<Semaphore>>,
    /// While set, `conversation_info` fails.
    pub info_down: Arc<std::sync::atomic::AtomicBool>,
    /// `conversations.join` channels, recorded before `join_gate`.
    pub join_calls: Arc<Mutex<Vec<String>>>,
    pub join_gate: Option<Arc<Semaphore>>,
    pub join_fails: bool,
    /// The file names a snippet upload was asked for; the fake then refuses it.
    pub snippet_asked: Arc<Mutex<Vec<String>>>,
    /// The channel of each `conversation_history` call.
    pub history_asked: Arc<Mutex<Vec<String>>>,
    /// Write calls as "method args", recorded before `write_gate`.
    pub writes: Arc<Mutex<Vec<String>>>,
    /// Write methods that fail with a Slack error. Also: "delete lost" (no clear answer), "delete
    /// offline" (never sent), and for a look for one message "look" (fails) and "look gone".
    pub write_errors: Arc<Mutex<HashSet<&'static str>>>,
    /// When set, every write waits for a permit after it is recorded.
    pub write_gate: Option<Arc<Semaphore>>,
    /// When set, a write of this method tells the sender, then blocks its thread this long
    /// (not an async wait), so the core thread serves nothing meanwhile.
    pub write_block: Option<(&'static str, Duration, std::sync::mpsc::Sender<()>)>,
    pub posted: Arc<AtomicUsize>,
    /// `emoji.list` fails this many more times, then answers `emoji`.
    pub emoji_failures: Arc<AtomicUsize>,
    pub emoji: Vec<(String, slack_api::EmojiValue)>,
    /// `search` answers by (api query, page); a missing one is an empty page.
    pub search_pages: HashMap<(String, u32), slack_api::SearchPage>,
    /// `search` fails with a Slack error.
    pub search_fails: bool,
    /// `search` fails once for each of these "api query|page".
    pub search_fail_once: Arc<Mutex<HashSet<String>>>,
    /// `search` for this api query waits for a permit.
    pub search_gates: HashMap<String, Arc<Semaphore>>,
    /// `search` calls as "api query|page".
    pub search_calls: Arc<Mutex<Vec<String>>>,
    /// `search` calls answered.
    pub searches_done: Arc<AtomicUsize>,
    /// Whole histories by channel, oldest first: `history_range` and `conversation_history`
    /// answer from them as Slack would.
    pub full: HashMap<String, Vec<Message>>,
    /// `history_range` calls on `full` channels as "channel oldest latest inclusive limit".
    pub range_calls: Arc<Mutex<Vec<String>>>,
    /// `conversations.info` by channel; a channel not listed is `channel_not_found`.
    pub infos: HashMap<String, slack_api::ConversationInfo>,
    /// `history_range` fails for these channels.
    pub range_errors: HashSet<String>,
    /// Each `conversation_history` call takes the next entry, if any: it waits for the
    /// permit, then answers the page.
    pub history_queue: HistoryQueue,
    /// `conversation_history` calls answered from `history_queue`.
    pub history_done: Arc<AtomicUsize>,
}

/// The reply number of the newest reply of an endless thread; reply `k` has ts `root + k` s.
pub const ENDLESS_NEWEST: u64 = 100_000;

/// What Slack's `conversations.history` gives for a range of `all` (oldest first): the
/// `limit` closest to `latest` when set, else closest to `oldest`; newest first (confirmed
/// live).
pub fn range_of(
    all: &[Message],
    oldest: Option<&str>,
    latest: Option<&str>,
    inclusive: bool,
    limit: u32,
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
    let page: Vec<&Message> = if latest.is_some() || oldest.is_none() {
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
    fn set(&self, error: &'static str) -> bool {
        self.write_errors.lock().unwrap().contains(error)
    }

    /// Whether the call fails is decided when it is recorded.
    pub async fn write(&self, method: &'static str, args: String) -> slack_api::Result<()> {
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
pub fn posted_ts(n: usize) -> String {
    format!("{}.000100", 1_800_000_000 + n)
}

pub fn internal_error() -> slack_api::Error {
    slack_api::Error::Slack {
        code: "internal_error".into(),
    }
}

/// A real transport error: a connection to a closed local port.
pub async fn http_error() -> slack_api::Error {
    let client = slack_api::Client::new(
        slack_api::Session::new("t", "d"),
        "http://127.0.0.1:1/api/".parse().unwrap(),
        "test",
    );
    let err = client.auth_test().await.unwrap_err();
    assert!(matches!(err, slack_api::Error::Http(_)), "{err:?}");
    err
}

impl AppSource for Fake {}
impl slack_core::ChannelAdminSource for Fake {}
impl PeopleSource for Fake {}

impl SlackSource for Fake {
    async fn conversation_info(
        &self,
        channel: &str,
    ) -> slack_api::Result<slack_api::ConversationInfo> {
        if let Some(g) = &self.info_gate {
            g.acquire().await.unwrap().forget();
        }
        let down = self.info_down.load(std::sync::atomic::Ordering::SeqCst);
        self.infos
            .get(channel)
            .filter(|_| !down)
            .cloned()
            .ok_or_else(|| slack_api::Error::Slack {
                code: "channel_not_found".into(),
            })
    }
    async fn get_snippet_upload_url(
        &self,
        filename: &str,
        _length: u64,
        _snippet_type: Option<&str>,
    ) -> slack_api::Result<slack_api::UploadSlot> {
        self.snippet_asked.lock().unwrap().push(filename.into());
        Err(slack_api::Error::Unsupported)
    }

    async fn join(&self, channel: &str) -> slack_api::Result<slack_api::ChannelInfo> {
        self.join_calls.lock().unwrap().push(channel.into());
        if let Some(g) = &self.join_gate {
            g.acquire().await.unwrap().forget();
        }
        if self.join_fails {
            return Err(slack_api::Error::Slack {
                code: "is_archived".into(),
            });
        }
        let info = &self.infos[channel];
        Ok(slack_api::ChannelInfo {
            id: info.id.clone(),
            name: info.name.clone(),
            is_private: info.is_private,
            is_archived: false,
            is_member: true,
            num_members: Some(3),
            topic: None,
            purpose: None,
            created: None,
        })
    }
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
        // Holds the core thread until the test lets go (30 s at most), then says it is over.
        if let Some(gate) = &self.boot_block {
            let _ = gate.lock().unwrap().recv_timeout(Duration::from_secs(30));
            if let Some(tx) = &self.boot_entered {
                let _ = tx.send(());
            }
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
            // A gated failure waits for its permit, so a test can act while the request is out.
            if let Some(g) = &self.range_gate {
                self.range_calls
                    .lock()
                    .unwrap()
                    .push(format!("{channel} fails"));
                g.acquire().await.unwrap().forget();
            }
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
            if let Some(g) = &self.range_gate {
                g.acquire().await.unwrap().forget();
            }
            return Ok(range_of(all, oldest, latest, inclusive, limit));
        }
        if inclusive && limit == 1 {
            if self.set("look") {
                return Err(internal_error());
            }
            let there = (!self.set("look gone")).then(|| Message {
                ts: latest.unwrap().into(),
                ..Default::default()
            });
            return Ok(HistoryPage {
                messages: there.into_iter().collect(),
                has_more: true,
                next_cursor: None,
            });
        }
        assert!(oldest.is_none() && !inclusive, "older pages only");
        // The newest page, asked to look for a post.
        let Some(latest) = latest else {
            let now = self.history_now.lock().unwrap().get(channel).cloned();
            let page = now.or_else(|| self.history.get(channel).cloned());
            return Ok(page.unwrap_or_else(empty_page));
        };
        self.older_calls
            .lock()
            .unwrap()
            .push(format!("{channel} {latest}"));
        let key = (channel.to_string(), latest.to_string());
        Ok(self.older.get(&key).cloned().unwrap_or_else(empty_page))
    }
    async fn conversation_history(
        &self,
        channel: &str,
        limit: u32,
        _cursor: Option<&str>,
    ) -> slack_api::Result<HistoryPage> {
        self.history_asked.lock().unwrap().push(channel.into());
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
            return Ok(range_of(all, None, None, false, limit));
        }
        if self.set("history") {
            return Err(internal_error());
        }
        if let Some(code) = self.history_errors.get(channel) {
            return Err(slack_api::Error::Slack { code: code.clone() });
        }
        if let Some(p) = self.history_now.lock().unwrap().get(channel) {
            return Ok(p.clone());
        }
        Ok(self
            .history
            .get(channel)
            .cloned()
            .unwrap_or_else(empty_page))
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
        if let Some(code) = &self.replies_error {
            return Err(slack_api::Error::Slack { code: code.clone() });
        }
        let n: usize = cursor.map_or(0, |c| c.trim_start_matches('p').parse().unwrap());
        if self.endless_threads {
            let parent = api_msg(ts, "U1", "parent");
            let base: u64 = ts.split('.').next().unwrap().parse().unwrap();
            let newest = ENDLESS_NEWEST - n as u64 * limit as u64;
            let replies = (newest + 1 - limit as u64..=newest).map(|k| Message {
                thread_ts: Some(ts.into()),
                ..api_msg(&format!("{}.000100", base + k), "U2", &format!("r{k}"))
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
        self.write("delete", format!("{channel} {ts}")).await?;
        if self.set("delete offline") {
            return Err(http_error().await);
        }
        match self.set("delete lost") {
            true => Err(internal_error()),
            false => Ok(()),
        }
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
    async fn search_sorted(
        &self,
        api_query: &str,
        page: u32,
        _sort: slack_api::SearchSort,
    ) -> slack_api::Result<slack_api::SearchPage> {
        self.search(api_query, page).await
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

pub fn user(id: &str, display: &str) -> User {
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

pub fn api_conv(id: &str, name: &str, kind: ApiKind, peer: Option<&str>) -> Conversation {
    Conversation {
        id: id.into(),
        name: name.into(),
        kind,
        is_private: kind != ApiKind::Channel,
        is_archived: false,
        is_member: true,
        is_open: None,
        is_general: None,
        user: peer.map(Into::into),
        members: vec![],
        latest: None,
        last_read: None,
    }
}

pub fn api_msg(ts: &str, user: &str, text: &str) -> Message {
    Message {
        ts: ts.into(),
        user: Some(user.into()),
        text: text.into(),
        edited: false,
        reply_count: 0,
        thread_ts: None,
        latest_reply: None,
        reply_users: Vec::new(),
        subtype: None,
        bot_id: None,
        username: None,
        reactions: Vec::new(),
        files: None,
        ..Default::default()
    }
}

/// Channels `general` and `news`, DMs with U1..U6, all peers known to `users.info`.
pub fn fake(auth: AuthResult) -> Fake {
    let peers = ["U1", "U2", "U3", "U4", "U5", "U6"];
    let ims: Vec<_> = peers
        .iter()
        .enumerate()
        .map(|(i, p)| api_conv(&format!("D{}", i + 1), "", ApiKind::Im, Some(p)))
        .collect();
    let boot = UserBoot {
        self_user: User {
            avatar_url: Some("https://example.test/me.png".into()),
            ..user("U0", "me")
        },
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
        sidebar_behavior: None,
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
        range_gate: None,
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
        replies_error: None,
        info_gate: None,
        info_down: Default::default(),
        join_calls: Default::default(),
        join_gate: None,
        join_fails: false,
        snippet_asked: Default::default(),
        history_asked: Default::default(),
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
        infos: HashMap::new(),
        range_errors: HashSet::new(),
        history_queue: Arc::default(),
        history_done: Arc::default(),
    }
}

pub fn cached_store() -> Store {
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

pub fn start(store: Store, fake: Fake) -> (Core, Receiver<()>) {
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

/// Waits until `pred` holds, and gives that view. Asked on each publish, and every 50 ms for
/// what `pred` reads beside the view: a write held at its gate is recorded with no publish.
pub fn wait_for(
    core: &Core,
    rx: &Receiver<()>,
    pred: impl Fn(&ViewState) -> bool,
) -> Arc<ViewState> {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let v = core.view();
        if pred(&v) {
            return v;
        }
        let left = deadline.saturating_duration_since(Instant::now());
        match rx.recv_timeout(left.min(Duration::from_millis(50))) {
            Ok(()) => {}
            Err(RecvTimeoutError::Timeout) if !left.is_zero() => {}
            Err(_) => panic!("no matching publish; last view: {:?}", core.view()),
        }
    }
}

mod helpers;
pub use helpers::*;
