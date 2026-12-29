//! Shared fake Slack source and helpers for the realtime tests. Paused tokio time, no
//! network.

#![allow(dead_code)]

pub use slack_api::{
    AuthTest, Conversation, ConversationCounts, ConversationKind as ApiKind, Counts, Event,
    GatewayEvent, GatewaySender, HistoryPage, Message, OutFrame, OwnPresence, Team, User, UserBoot,
};
pub use slack_core::*;
pub use slack_store::{Store, WorkspaceRecord};
pub use std::collections::{HashMap, HashSet};
pub use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
pub use std::sync::{Arc, Mutex};
pub use std::time::Duration;
pub use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
pub use tokio::sync::{Notify, Semaphore};

pub const ME: &str = "U0";

pub struct Fake {
    pub boot: Arc<Mutex<UserBoot>>,
    pub counts: Arc<Mutex<Counts>>,
    /// The next `counts` calls are rate limited for these waits, one each.
    pub counts_limits: Arc<Mutex<Vec<Duration>>>,
    /// The same for `user_boot`, `conversation_history` and `replies`.
    pub boot_limits: Arc<Mutex<Vec<Duration>>>,
    pub history_limits: Arc<Mutex<Vec<Duration>>>,
    pub replies_limits: Arc<Mutex<Vec<Duration>>>,
    /// The next `conversation_history` of these channels does not reach Slack.
    pub history_unreached: Arc<Mutex<HashSet<String>>>,
    /// Latest pages by channel.
    pub history: Arc<Mutex<HashMap<String, HistoryPage>>>,
    /// `history_range` answers by (channel, latest).
    pub older: HashMap<(String, String), HistoryPage>,
    /// One `replies` page per thread ts.
    pub threads: Arc<Mutex<HashMap<String, HistoryPage>>>,
    /// The one `subscriptions.thread.getView` page; `None` refuses the call.
    pub threads_page: Arc<Mutex<Option<slack_api::ThreadsView>>>,
    /// Calls by method name, for refetch checks.
    pub calls: Arc<Mutex<Vec<String>>>,
    /// When set, `post_message` waits for a permit before it answers.
    pub post_gate: Option<Arc<Semaphore>>,
    /// `post_message` fails.
    pub post_fails: bool,
    /// `post_message` fails for these texts.
    pub post_fail_texts: Arc<Mutex<HashSet<String>>>,
    /// Per call, counted from 0 as calls come in: call `n` waits for a permit of gate `n`.
    pub post_call_gates: Vec<Arc<Semaphore>>,
    /// `post_message` fails for these calls (counted from 0 as calls come in).
    pub post_fail_calls: HashSet<usize>,
    pub post_calls: AtomicUsize,
    /// When set, `conversation_history` waits for a permit after it is recorded.
    pub history_gate: Gate,
    /// The same for `history_range`.
    pub older_gate: Gate,
    /// When set, `replies` waits for a permit after it is recorded.
    pub replies_gate: Gate,
    /// When set, `replies` says the thread is gone.
    pub replies_gone: Arc<AtomicBool>,
    /// When set, `user_boot` waits for a permit after it read its answer.
    pub boot_gate: Gate,
    /// When set, `user_info` waits for a permit.
    pub user_gate: Gate,
    /// When set, `conversations_close` waits for a permit before Slack closes it.
    pub close_gate: Gate,
    /// When set, `conversations.info` answers for any id, after a permit: a channel outside the
    /// sidebar.
    pub info_gate: Gate,
    /// When set, `leave` waits for a permit after it is recorded.
    pub leave_gate: Gate,
    /// `delete_message` and `history_range` get no clear answer.
    pub lost: Arc<AtomicBool>,
    /// `leave` fails.
    pub leave_fails: Arc<AtomicBool>,
    /// `conversations_close` fails.
    pub close_fails: Arc<AtomicBool>,
    /// What `users.getPresence` answers, read as the call comes in; `None` refuses it.
    pub own: Arc<Mutex<Option<OwnPresence>>>,
    /// When set, `users.getPresence` waits for a permit after it read its answer.
    pub own_gate: Gate,
    /// When set, `users.setPresence` waits for a permit after it is recorded.
    pub away_gate: Gate,
    /// `users.setPresence` fails; read after the gate.
    pub away_fails: Arc<AtomicBool>,
    /// Ids `user_info` was asked for.
    pub user_calls: Arc<Mutex<Vec<String>>>,
    pub posted: AtomicUsize,
    /// Handed out once, at the first `realtime` call.
    pub realtime: Mutex<Option<Realtime>>,
    /// What `emoji.list` answers, read as the call comes in; `None` fails it.
    pub emoji: Arc<Mutex<EmojiAnswer>>,
    /// When set, `emoji.list` waits for a permit after it read its answer.
    pub emoji_gate: Gate,
    /// Emoji can be added, as in the demo.
    pub emoji_addable: bool,
    /// When set, `emoji_add` waits for a permit after it is recorded.
    pub emoji_add_gate: Gate,
    /// `emoji_add` fails with this Slack code; read after the gate.
    pub emoji_add_fails: Arc<Mutex<Option<String>>>,
    /// Team ids `realtime` was asked for.
    pub realtime_teams: Arc<Mutex<Vec<String>>>,
    /// Frames the core sent over the gateway.
    pub out: Arc<Mutex<UnboundedReceiver<OutFrame>>>,
}

/// (name, `emoji.list` value) pairs, or a failure.
pub type EmojiAnswer = Option<Vec<(String, String)>>;

/// A gate a test can put up after start: calls wait for a permit while it is set.
pub type Gate = Arc<Mutex<Option<Arc<Semaphore>>>>;

pub async fn pass(gate: &Gate) {
    let g = gate.lock().unwrap().clone();
    if let Some(g) = g {
        g.acquire().await.unwrap().forget();
    }
}

impl Fake {
    pub fn call(&self, c: String) {
        self.calls.lock().unwrap().push(c);
    }

    fn lose(&self) -> slack_api::Result<()> {
        let code = "internal_error".into();
        let lost = self.lost.load(Ordering::SeqCst);
        (!lost)
            .then_some(())
            .ok_or(slack_api::Error::Slack { code })
    }
}

/// The next queued rate limit, if any.
fn limited(limits: &Mutex<Vec<Duration>>) -> slack_api::Result<()> {
    let mut limits = limits.lock().unwrap();
    if limits.is_empty() {
        return Ok(());
    }
    Err(slack_api::Error::RateLimited {
        retry_after: limits.remove(0),
    })
}

pub fn empty_page() -> HistoryPage {
    HistoryPage {
        messages: vec![],
        has_more: false,
        next_cursor: None,
    }
}

impl AppSource for Fake {}
impl slack_core::ChannelAdminSource for Fake {}
impl PeopleSource for Fake {}

impl SlackSource for Fake {
    fn demo_dialogs(&self) -> bool {
        self.emoji_addable
    }
    async fn emoji_list(&self) -> slack_api::Result<slack_api::EmojiList> {
        self.call("emoji.list".into());
        let list = self.emoji.lock().unwrap().clone();
        pass(&self.emoji_gate).await;
        let list = list.ok_or(slack_api::Error::Unsupported)?;
        Ok(slack_api::EmojiList {
            emoji: list.into_iter().map(|(n, v)| (n, v.into())).collect(),
        })
    }
    async fn emoji_add(
        &self,
        name: &str,
        what: &NewEmoji,
    ) -> slack_api::Result<slack_api::EmojiValue> {
        self.call(format!("emoji_add {name} {what:?}"));
        pass(&self.emoji_add_gate).await;
        if let Some(code) = self.emoji_add_fails.lock().unwrap().clone() {
            return Err(slack_api::Error::Slack { code });
        }
        Ok(match what {
            NewEmoji::Alias(target) => slack_api::EmojiValue::Alias(target.clone()),
            NewEmoji::Picture(_) => slack_api::EmojiValue::Url(format!(
                "https://emoji.slack-edge.com/T1/{name}/1.png?t=file-token"
            )),
        })
    }
    async fn auth_test(&self) -> slack_api::Result<AuthTest> {
        Ok(AuthTest {
            user_id: ME.into(),
            team_id: "T1".into(),
            team: "Acme".into(),
            url: "https://acme.slack.com/".parse().unwrap(),
            user: Some("me".into()),
        })
    }
    async fn user_boot(&self) -> slack_api::Result<UserBoot> {
        self.call("boot".into());
        limited(&self.boot_limits)?;
        let boot = self.boot.lock().unwrap().clone();
        pass(&self.boot_gate).await;
        Ok(boot)
    }
    async fn conversation_info(
        &self,
        channel: &str,
    ) -> slack_api::Result<slack_api::ConversationInfo> {
        if self.info_gate.lock().unwrap().is_none() {
            return Err(slack_api::Error::Unsupported);
        }
        pass(&self.info_gate).await;
        let note = || slack_api::ConversationNote {
            value: String::new(),
            creator: None,
            last_set: None,
        };
        Ok(slack_api::ConversationInfo {
            id: channel.into(),
            name: "elsewhere".into(),
            is_private: false,
            is_general: false,
            is_archived: false,
            is_member: Some(false),
            is_im: false,
            is_mpim: false,
            is_org_mandatory: false,
            is_starred: false,
            creator: None,
            user: None,
            created: None,
            topic: note(),
            purpose: note(),
            num_members: None,
        })
    }
    async fn counts(&self) -> slack_api::Result<Counts> {
        self.call("counts".into());
        limited(&self.counts_limits)?;
        Ok(self.counts.lock().unwrap().clone())
    }
    async fn conversation_history(
        &self,
        channel: &str,
        _limit: u32,
        _cursor: Option<&str>,
    ) -> slack_api::Result<HistoryPage> {
        self.call(format!("history {channel}"));
        limited(&self.history_limits)?;
        if self.history_unreached.lock().unwrap().remove(channel) {
            return Err(slack_api::ProxyError::Unreachable.into());
        }
        pass(&self.history_gate).await;
        let h = self.history.lock().unwrap();
        Ok(h.get(channel).cloned().unwrap_or_else(empty_page))
    }
    async fn user_info(&self, user: &str) -> slack_api::Result<User> {
        self.user_calls.lock().unwrap().push(user.to_string());
        pass(&self.user_gate).await;
        Ok(user_of(user, &format!("Peer {user}")))
    }
    async fn users_get_presence(&self) -> slack_api::Result<OwnPresence> {
        self.call("get presence".into());
        let own = *self.own.lock().unwrap();
        pass(&self.own_gate).await;
        own.ok_or(slack_api::Error::Unsupported)
    }
    async fn set_presence(&self, away: bool) -> slack_api::Result<()> {
        self.call(format!("away {away}"));
        pass(&self.away_gate).await;
        if self.away_fails.load(Ordering::SeqCst) {
            return Err(slack_api::Error::Slack {
                code: "internal_error".into(),
            });
        }
        Ok(())
    }
    async fn history_range(
        &self,
        channel: &str,
        _oldest: Option<&str>,
        latest: Option<&str>,
        _inclusive: bool,
        _limit: u32,
    ) -> slack_api::Result<HistoryPage> {
        self.lose()?;
        pass(&self.older_gate).await;
        let key = (channel.to_string(), latest.unwrap_or_default().to_string());
        Ok(self.older.get(&key).cloned().unwrap_or_else(empty_page))
    }
    async fn threads_view(
        &self,
        _current_ts: Option<&str>,
        _limit: u32,
    ) -> slack_api::Result<slack_api::ThreadsView> {
        self.call("threads".into());
        let page = self.threads_page.lock().unwrap().clone();
        page.ok_or(slack_api::Error::Unsupported)
    }
    async fn replies(
        &self,
        channel: &str,
        ts: &str,
        _limit: u32,
        _cursor: Option<&str>,
    ) -> slack_api::Result<HistoryPage> {
        self.call(format!("replies {channel} {ts}"));
        limited(&self.replies_limits)?;
        pass(&self.replies_gate).await;
        if self.replies_gone.load(Ordering::SeqCst) {
            return Err(slack_api::Error::Slack {
                code: "thread_not_found".into(),
            });
        }
        let t = self.threads.lock().unwrap();
        Ok(t.get(ts).cloned().unwrap_or_else(empty_page))
    }
    async fn post_message(
        &self,
        channel: &str,
        text: &str,
        thread_ts: Option<&str>,
        _reply_broadcast: bool,
    ) -> slack_api::Result<Message> {
        self.call(format!("post {channel} {text}"));
        let call = self.post_calls.fetch_add(1, Ordering::SeqCst);
        if let Some(g) = &self.post_gate {
            g.acquire().await.unwrap().forget();
        }
        if let Some(g) = self.post_call_gates.get(call) {
            g.acquire().await.unwrap().forget();
        }
        if self.post_fails
            || self.post_fail_calls.contains(&call)
            || self.post_fail_texts.lock().unwrap().contains(text)
        {
            return Err(slack_api::Error::Slack {
                code: "cant_do_that".into(),
            });
        }
        let n = self.posted.fetch_add(1, Ordering::SeqCst);
        Ok(Message {
            thread_ts: thread_ts.map(Into::into),
            ..msg(&posted_ts(n), ME, text)
        })
    }
    async fn update_message(&self, _: &str, _: &str, _: &str) -> slack_api::Result<()> {
        Ok(())
    }
    async fn delete_message(&self, _: &str, _: &str) -> slack_api::Result<()> {
        self.lose()
    }
    async fn search(&self, _: &str, _: u32) -> slack_api::Result<slack_api::SearchPage> {
        Err(slack_api::Error::Slack {
            code: "not_used".into(),
        })
    }
    async fn mark(&self, channel: &str, ts: &str) -> slack_api::Result<()> {
        self.call(format!("mark {channel} {ts}"));
        Ok(())
    }
    async fn leave(&self, channel: &str) -> slack_api::Result<()> {
        self.call(format!("leave {channel}"));
        pass(&self.leave_gate).await;
        if self.leave_fails.load(Ordering::SeqCst) {
            return Err(slack_api::Error::Slack {
                code: "internal_error".into(),
            });
        }
        Ok(())
    }
    async fn conversations_close(&self, channel: &str) -> slack_api::Result<()> {
        self.call(format!("close {channel}"));
        pass(&self.close_gate).await;
        if self.close_fails.load(Ordering::SeqCst) {
            return Err(slack_api::Error::Slack {
                code: "internal_error".into(),
            });
        }
        list_open(&self.boot, channel, false);
        Ok(())
    }
    async fn open_conversation(&self, users: &[String]) -> slack_api::Result<String> {
        self.call(format!("open {}", users.join(",")));
        let id = if users.len() == 1 { "D1" } else { "G1" };
        list_open(&self.boot, id, true);
        Ok(id.into())
    }
    async fn resume_conversation(&self, channel: &str) -> slack_api::Result<()> {
        self.call(format!("open {channel}"));
        list_open(&self.boot, channel, true);
        Ok(())
    }
    async fn prefs_set(&self, name: &str, value: &str) -> slack_api::Result<()> {
        self.call(format!("prefs {name} {value}"));
        Ok(())
    }
    async fn prefs_set_many(
        &self,
        prefs: &serde_json::Map<String, serde_json::Value>,
    ) -> slack_api::Result<()> {
        self.call(format!("prefs {prefs:?}"));
        Ok(())
    }
    async fn prefs_set_notification(
        &self,
        name: &str,
        value: &str,
        _: &slack_api::NotifyTarget,
        _: bool,
    ) -> slack_api::Result<()> {
        self.call(format!("notify {name} {value}"));
        Ok(())
    }
    async fn add_reaction(&self, _: &str, _: &str, _: &str) -> slack_api::Result<()> {
        Ok(())
    }
    async fn remove_reaction(&self, _: &str, _: &str, _: &str) -> slack_api::Result<()> {
        Ok(())
    }
    fn realtime(&self, team_id: &str) -> Option<Realtime> {
        self.realtime_teams
            .lock()
            .unwrap()
            .push(team_id.to_string());
        self.realtime.lock().unwrap().take()
    }
}

/// Marks DM or group DM `id` open or closed in boot, as Slack does.
pub fn list_open(boot: &Mutex<UserBoot>, id: &str, open: bool) {
    let mut b = boot.lock().unwrap();
    b.is_open.retain(|o| o != id);
    if open {
        b.is_open.push(id.into());
    }
    let b = &mut *b;
    for c in b.ims.iter_mut().chain(b.mpims.iter_mut()) {
        if c.id == id {
            c.is_open = Some(open);
        }
    }
}

/// The ts the fake gives the `n`th posted message (from 0).
pub fn posted_ts(n: usize) -> String {
    format!("{}.000100", 1_800_000_000 + n)
}

pub fn user_of(id: &str, display: &str) -> User {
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
        is_open: Some(true),
        is_general: None,
        user: peer.map(Into::into),
        members: vec![],
        latest: None,
        last_read: None,
    }
}

pub fn msg(ts: &str, user: &str, text: &str) -> Message {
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

pub fn reply(ts: &str, root: &str, user: &str, text: &str) -> Message {
    Message {
        thread_ts: Some(root.into()),
        ..msg(ts, user, text)
    }
}

/// Newest first, as Slack returns them.
pub fn page(msgs: &[(&str, &str, &str)], has_more: bool) -> HistoryPage {
    HistoryPage {
        messages: msgs
            .iter()
            .rev()
            .map(|(ts, u, text)| msg(ts, u, text))
            .collect(),
        has_more,
        next_cursor: has_more.then(|| "next".into()),
    }
}

pub const A: &str = "1700000100.000100";
pub const B: &str = "1700000200.000100";
pub const C: &str = "1700000300.000100";
pub const D: &str = "1700000400.000100";
pub const E: &str = "1700000500.000100";

pub fn counts(entries: &[(&str, bool, u32, &str, &str)]) -> Counts {
    let c =
        |&(id, has_unreads, mention_count, latest, last_read): &(&str, bool, u32, &str, &str)| {
            ConversationCounts {
                id: id.into(),
                has_unreads,
                mention_count,
                latest: Some(latest.into()),
                last_read: Some(last_read.into()),
            }
        };
    Counts {
        channels: entries
            .iter()
            .filter(|e| e.0.starts_with('C'))
            .map(c)
            .collect(),
        mpims: entries
            .iter()
            .filter(|e| e.0.starts_with('G'))
            .map(c)
            .collect(),
        ims: entries
            .iter()
            .filter(|e| e.0.starts_with('D'))
            .map(c)
            .collect(),
        threads: Default::default(),
    }
}

/// Channels C1 `general` and C2 `news`, DM D1 with U1, group DM G1 with U1 and U2; all read
/// at B. C1 holds A and B.
pub fn fake() -> (Fake, UnboundedSender<GatewayEvent>) {
    let mut g1 = api_conv("G1", "mpdm-u1--u2-1", ApiKind::Mpim, None);
    g1.members = vec![ME.into(), "U1".into(), "U2".into()];
    let boot = UserBoot {
        self_user: User {
            avatar_url: Some("https://example.test/me.png".into()),
            ..user_of(ME, "me")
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
        is_open: vec!["D1".into(), "G1".into()],
        muted: Default::default(),
        channel_sort: None,
        sidebar_behavior: None,
        enterprise_id: None,
        notify_prefs: Default::default(),
        ims: vec![api_conv("D1", "", ApiKind::Im, Some("U1"))],
        mpims: vec![g1],
    };
    let read = |id| (id, false, 0, B, B);
    let mut history = HashMap::new();
    history.insert(
        "C1".to_string(),
        page(&[(A, "U1", "one"), (B, "U2", "two")], false),
    );
    history.insert("D1".to_string(), page(&[(B, "U1", "hi")], false));
    let (tx, rx) = unbounded_channel();
    let (sender, out) = GatewaySender::recording();
    let f = Fake {
        boot: Arc::new(Mutex::new(boot)),
        counts: Arc::new(Mutex::new(counts(&[
            read("C1"),
            read("C2"),
            read("D1"),
            read("G1"),
        ]))),
        counts_limits: Arc::default(),
        boot_limits: Arc::default(),
        history_limits: Arc::default(),
        replies_limits: Arc::default(),
        history_unreached: Arc::default(),
        history: Arc::new(Mutex::new(history)),
        older: HashMap::new(),
        threads: Arc::default(),
        threads_page: Arc::default(),
        calls: Arc::default(),
        post_gate: None,
        post_fails: false,
        post_fail_texts: Arc::default(),
        post_call_gates: Vec::new(),
        post_fail_calls: HashSet::new(),
        post_calls: AtomicUsize::new(0),
        history_gate: Arc::default(),
        older_gate: Arc::default(),
        replies_gate: Arc::default(),
        replies_gone: Arc::default(),
        boot_gate: Arc::default(),
        user_gate: Arc::default(),
        close_gate: Arc::default(),
        info_gate: Arc::default(),
        leave_gate: Arc::default(),
        lost: Arc::default(),
        leave_fails: Arc::default(),
        close_fails: Arc::default(),
        own: Arc::default(),
        own_gate: Arc::default(),
        away_gate: Arc::default(),
        away_fails: Arc::default(),
        user_calls: Arc::default(),
        posted: AtomicUsize::new(0),
        realtime: Mutex::new(Some(Realtime::from_channel(rx).with_sender(sender))),
        emoji: Arc::new(Mutex::new(Some(Vec::new()))),
        emoji_gate: Arc::default(),
        emoji_addable: false,
        emoji_add_gate: Arc::default(),
        emoji_add_fails: Arc::default(),
        realtime_teams: Arc::default(),
        out: Arc::new(Mutex::new(out)),
    };
    (f, tx)
}

pub fn store_with_workspace() -> Store {
    with_workspace(Store::open_in_memory().unwrap())
}

pub fn with_workspace(store: Store) -> Store {
    store
        .put_workspace(&WorkspaceRecord {
            team_id: "T1".into(),
            team_name: "Acme".into(),
            team_url: "https://acme.slack.com/".into(),
            self_user_id: ME.into(),
            icon_url: None,
        })
        .unwrap();
    store
}

pub struct Run {
    pub core: Core,
    pub n: Arc<Notify>,
    pub gw: UnboundedSender<GatewayEvent>,
}

impl Run {
    pub fn send(&self, cmd: Command) {
        self.core.send(cmd);
    }

    pub fn event(&self, e: Event) {
        self.gw.send(GatewayEvent::Event(e)).unwrap();
    }

    pub fn gateway(&self, e: GatewayEvent) {
        self.gw.send(e).unwrap();
    }

    pub async fn until(&self, pred: impl Fn(&ViewState) -> bool) -> Arc<ViewState> {
        let wait = async {
            loop {
                let v = self.core.view();
                if pred(&v) {
                    return v;
                }
                self.n.notified().await;
            }
        };
        match tokio::time::timeout(Duration::from_secs(60), wait).await {
            Ok(v) => v,
            Err(_) => panic!("no matching publish; last view: {:?}", self.core.view()),
        }
    }

    /// Lets every queued command and event run to the end.
    pub async fn settle(&self) {
        tokio::time::sleep(Duration::from_millis(50)).await;
    }

    pub async fn open(&self, id: &str, rows: usize) -> Arc<ViewState> {
        self.send(Command::OpenChannel(id.into()));
        self.until(|v| v.selected.as_deref() == Some(id) && v.messages.len() == rows)
            .await
    }
}

/// Starts on `store` and waits for the first sync and the gateway's `Connected`.
pub async fn start_on(store: Store, f: Fake, gw: UnboundedSender<GatewayEvent>) -> Run {
    let n = Arc::new(Notify::new());
    let notify = n.clone();
    let core = Core::start_in_runtime(
        store,
        f,
        chrono_tz::Europe::Brussels,
        MediaOptions::default(),
        move || notify.notify_one(),
    );
    let run = Run { core, n, gw };
    run.until(|v| v.status == Status::Ready).await;
    run.gateway(GatewayEvent::Connected);
    run.settle().await;
    run
}

pub async fn start(f: Fake, gw: UnboundedSender<GatewayEvent>) -> Run {
    start_on(store_with_workspace(), f, gw).await
}

pub fn row<'a>(v: &'a ViewState, id: &str) -> &'a ChannelRow {
    v.sections
        .iter()
        .flat_map(|s| &s.rows)
        .find(|r| r.id == id)
        .unwrap_or_else(|| panic!("no row {id}"))
}

pub fn has_row(v: &ViewState, id: &str) -> bool {
    v.sections.iter().flat_map(|s| &s.rows).any(|r| r.id == id)
}

pub fn texts(rows: &[Arc<MessageRow>]) -> Vec<String> {
    rows.iter()
        .map(|r| {
            r.spans
                .iter()
                .map(|s| match s {
                    Span::Text { text, .. } => text.clone(),
                    other => format!("{other:?}"),
                })
                .collect()
        })
        .collect()
}

pub fn new_message(channel: &str, m: Message) -> Event {
    Event::Message {
        channel: channel.into(),
        message: m,
    }
}

pub fn send_text(channel: &str, text: &str) -> Command {
    Command::Send {
        channel: channel.into(),
        thread_ts: None,
        text: text.into(),
        broadcast: false,
    }
}

/// Holds every call behind `gate` from now on.
pub fn hold(gate: &Gate) {
    *gate.lock().unwrap() = Some(Arc::new(Semaphore::new(0)));
}

/// Lets held calls go and stops holding.
pub fn release(gate: &Gate) {
    if let Some(s) = gate.lock().unwrap().take() {
        s.add_permits(100);
    }
}

pub async fn reconnect(r: &Run) {
    r.gateway(GatewayEvent::Disconnected {
        retry_in: Duration::from_secs(1),
    });
    r.gateway(GatewayEvent::Connected);
}

/// One `replies` page: the parent `root` and `replies` (ts, text) from U2.
pub fn thread_page(root: (&str, &str), replies: &[(&str, &str)]) -> HistoryPage {
    let mut parent = msg(root.0, "U1", root.1);
    parent.thread_ts = Some(root.0.into());
    parent.reply_count = replies.len() as u32;
    parent.latest_reply = replies.last().map(|r| r.0.into());
    HistoryPage {
        messages: std::iter::once(parent)
            .chain(replies.iter().map(|(ts, t)| reply(ts, root.0, "U2", t)))
            .collect(),
        has_more: false,
        next_cursor: None,
    }
}
