//! Realtime events against a fake source and a channel-fed gateway. Paused tokio time, no
//! network.

use slack_api::{
    AuthTest, Conversation, ConversationCounts, ConversationKind as ApiKind, Counts, Event,
    GatewayEvent, GatewaySender, HistoryPage, Message, OutFrame, Team, User, UserBoot,
};
use slack_core::*;
use slack_store::{Store, WorkspaceRecord};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use tokio::sync::{Notify, Semaphore};

const ME: &str = "U0";

struct Fake {
    boot: Arc<Mutex<UserBoot>>,
    counts: Arc<Mutex<Counts>>,
    /// Latest pages by channel.
    history: Arc<Mutex<HashMap<String, HistoryPage>>>,
    /// `history_range` answers by (channel, latest).
    older: HashMap<(String, String), HistoryPage>,
    /// One `replies` page per thread ts.
    threads: Arc<Mutex<HashMap<String, HistoryPage>>>,
    /// Calls by method name, for refetch checks.
    calls: Arc<Mutex<Vec<String>>>,
    /// When set, `post_message` waits for a permit before it answers.
    post_gate: Option<Arc<Semaphore>>,
    /// `post_message` fails.
    post_fails: bool,
    /// `post_message` fails for these texts.
    post_fail_texts: Arc<Mutex<HashSet<String>>>,
    /// Per call, counted from 0 as calls come in: call `n` waits for a permit of gate `n`.
    post_call_gates: Vec<Arc<Semaphore>>,
    /// `post_message` fails for these calls (counted from 0 as calls come in).
    post_fail_calls: HashSet<usize>,
    post_calls: AtomicUsize,
    /// When set, `conversation_history` waits for a permit after it is recorded.
    history_gate: Gate,
    /// When set, `replies` waits for a permit after it is recorded.
    replies_gate: Gate,
    /// When set, `user_boot` waits for a permit after it read its answer.
    boot_gate: Gate,
    /// When set, `user_info` waits for a permit.
    user_gate: Gate,
    posted: AtomicUsize,
    /// Handed out once, at the first `realtime` call.
    realtime: Mutex<Option<Realtime>>,
    /// Team ids `realtime` was asked for.
    realtime_teams: Arc<Mutex<Vec<String>>>,
    /// Frames the core sent over the gateway.
    out: Arc<Mutex<UnboundedReceiver<OutFrame>>>,
}

/// A gate a test can put up after start: calls wait for a permit while it is set.
type Gate = Arc<Mutex<Option<Arc<Semaphore>>>>;

async fn pass(gate: &Gate) {
    let g = gate.lock().unwrap().clone();
    if let Some(g) = g {
        g.acquire().await.unwrap().forget();
    }
}

impl Fake {
    fn call(&self, c: String) {
        self.calls.lock().unwrap().push(c);
    }
}

fn empty_page() -> HistoryPage {
    HistoryPage {
        messages: vec![],
        has_more: false,
        next_cursor: None,
    }
}

impl SlackSource for Fake {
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
        let boot = self.boot.lock().unwrap().clone();
        pass(&self.boot_gate).await;
        Ok(boot)
    }
    async fn counts(&self) -> slack_api::Result<Counts> {
        self.call("counts".into());
        Ok(self.counts.lock().unwrap().clone())
    }
    async fn conversation_history(
        &self,
        channel: &str,
        _limit: u32,
        _cursor: Option<&str>,
    ) -> slack_api::Result<HistoryPage> {
        self.call(format!("history {channel}"));
        pass(&self.history_gate).await;
        let h = self.history.lock().unwrap();
        Ok(h.get(channel).cloned().unwrap_or_else(empty_page))
    }
    async fn user_info(&self, user: &str) -> slack_api::Result<User> {
        pass(&self.user_gate).await;
        Ok(user_of(user, &format!("Peer {user}")))
    }
    async fn history_range(
        &self,
        channel: &str,
        _oldest: Option<&str>,
        latest: Option<&str>,
        _inclusive: bool,
        _limit: u32,
    ) -> slack_api::Result<HistoryPage> {
        let key = (channel.to_string(), latest.unwrap_or_default().to_string());
        Ok(self.older.get(&key).cloned().unwrap_or_else(empty_page))
    }
    async fn replies(
        &self,
        channel: &str,
        ts: &str,
        _limit: u32,
        _cursor: Option<&str>,
    ) -> slack_api::Result<HistoryPage> {
        self.call(format!("replies {channel} {ts}"));
        pass(&self.replies_gate).await;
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
        Ok(())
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

/// The ts the fake gives the `n`th posted message (from 0).
fn posted_ts(n: usize) -> String {
    format!("{}.000100", 1_800_000_000 + n)
}

fn user_of(id: &str, display: &str) -> User {
    User {
        id: id.into(),
        name: id.to_lowercase(),
        real_name: None,
        display_name: Some(display.into()),
        is_bot: false,
        deleted: false,
        avatar_url: None,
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
        is_open: Some(true),
        user: peer.map(Into::into),
        members: vec![],
        latest: None,
        last_read: None,
    }
}

fn msg(ts: &str, user: &str, text: &str) -> Message {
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
    }
}

fn reply(ts: &str, root: &str, user: &str, text: &str) -> Message {
    Message {
        thread_ts: Some(root.into()),
        ..msg(ts, user, text)
    }
}

/// Newest first, as Slack returns them.
fn page(msgs: &[(&str, &str, &str)], has_more: bool) -> HistoryPage {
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

const A: &str = "1700000100.000100";
const B: &str = "1700000200.000100";
const C: &str = "1700000300.000100";
const D: &str = "1700000400.000100";
const E: &str = "1700000500.000100";

fn counts(entries: &[(&str, bool, u32, &str, &str)]) -> Counts {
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
fn fake() -> (Fake, UnboundedSender<GatewayEvent>) {
    let mut g1 = api_conv("G1", "mpdm-u1--u2-1", ApiKind::Mpim, None);
    g1.members = vec![ME.into(), "U1".into(), "U2".into()];
    let boot = UserBoot {
        self_user: user_of(ME, "me"),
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
        history: Arc::new(Mutex::new(history)),
        older: HashMap::new(),
        threads: Arc::default(),
        calls: Arc::default(),
        post_gate: None,
        post_fails: false,
        post_fail_texts: Arc::default(),
        post_call_gates: Vec::new(),
        post_fail_calls: HashSet::new(),
        post_calls: AtomicUsize::new(0),
        history_gate: Arc::default(),
        replies_gate: Arc::default(),
        boot_gate: Arc::default(),
        user_gate: Arc::default(),
        posted: AtomicUsize::new(0),
        realtime: Mutex::new(Some(Realtime::from_channel(rx).with_sender(sender))),
        realtime_teams: Arc::default(),
        out: Arc::new(Mutex::new(out)),
    };
    (f, tx)
}

fn store_with_workspace() -> Store {
    let store = Store::open_in_memory().unwrap();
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

struct Run {
    core: Core,
    n: Arc<Notify>,
    gw: UnboundedSender<GatewayEvent>,
}

impl Run {
    fn send(&self, cmd: Command) {
        self.core.send(cmd);
    }

    fn event(&self, e: Event) {
        self.gw.send(GatewayEvent::Event(e)).unwrap();
    }

    fn gateway(&self, e: GatewayEvent) {
        self.gw.send(e).unwrap();
    }

    async fn until(&self, pred: impl Fn(&ViewState) -> bool) -> Arc<ViewState> {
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
    async fn settle(&self) {
        tokio::time::sleep(Duration::from_millis(50)).await;
    }

    async fn open(&self, id: &str, rows: usize) -> Arc<ViewState> {
        self.send(Command::OpenChannel(id.into()));
        self.until(|v| v.selected.as_deref() == Some(id) && v.messages.len() == rows)
            .await
    }
}

/// Starts on `store` and waits for the first sync and the gateway's `Connected`.
async fn start_on(store: Store, f: Fake, gw: UnboundedSender<GatewayEvent>) -> Run {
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

async fn start(f: Fake, gw: UnboundedSender<GatewayEvent>) -> Run {
    start_on(store_with_workspace(), f, gw).await
}

fn row<'a>(v: &'a ViewState, id: &str) -> &'a ChannelRow {
    v.sections
        .iter()
        .flat_map(|s| &s.rows)
        .find(|r| r.id == id)
        .unwrap_or_else(|| panic!("no row {id}"))
}

fn has_row(v: &ViewState, id: &str) -> bool {
    v.sections.iter().flat_map(|s| &s.rows).any(|r| r.id == id)
}

fn texts(rows: &[Arc<MessageRow>]) -> Vec<String> {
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

fn new_message(channel: &str, m: Message) -> Event {
    Event::Message {
        channel: channel.into(),
        message: m,
    }
}

#[tokio::test(start_paused = true)]
async fn new_message_in_open_channel_appends_row() {
    let (f, gw) = fake();
    let teams = f.realtime_teams.clone();
    let r = start(f, gw).await;
    assert_eq!(*teams.lock().unwrap(), ["T1"]);
    r.open("C1", 2).await;
    r.event(new_message("C1", msg(C, "U1", "three")));
    let v = r.until(|v| v.messages.len() == 3).await;
    assert_eq!(texts(&v.messages), ["one", "two", "three"]);
    assert_eq!(v.messages[2].author, "Peer U1");
    // A message for a conversation the sidebar does not hold is not shown anywhere.
    r.event(new_message("C9", msg(D, "U1", "elsewhere")));
    r.settle().await;
    assert_eq!(r.core.view().messages.len(), 3);
}

#[tokio::test(start_paused = true)]
async fn live_message_waits_while_jump_has_newer() {
    let (mut f, gw) = fake();
    // Around B: A and B up to it, C after it with more to load.
    f.older.insert(
        ("C1".into(), B.into()),
        page(&[(A, "U1", "one"), (B, "U2", "two")], false),
    );
    f.older.insert(
        ("C1".into(), String::new()),
        page(&[(C, "U1", "three")], true),
    );
    let r = start(f, gw).await;
    r.send(Command::JumpToMessage {
        channel: "C1".into(),
        ts: B.into(),
        thread_ts: None,
    });
    let v = r
        .until(|v| v.selected.as_deref() == Some("C1") && v.messages.len() == 3)
        .await;
    assert!(v.has_newer);

    r.event(new_message("C1", msg(E, "U1", "live")));
    r.settle().await;
    let v = r.core.view();
    assert_eq!(texts(&v.messages), ["one", "two", "three"]);
    assert!(v.has_newer);
}

#[tokio::test(start_paused = true)]
async fn new_message_elsewhere_marks_unread() {
    let (f, gw) = fake();
    let r = start(f, gw).await;
    r.open("C1", 2).await;
    assert!(!row(&r.core.view(), "C2").unread);
    r.event(new_message("C2", msg(C, "U1", "news")));
    let v = r.until(|v| row(v, "C2").unread).await;
    assert_eq!(
        row(&v, "C2").mentions,
        0,
        "a plain channel message is no mention"
    );
    assert_eq!(texts(&v.messages), ["one", "two"]);
    // Your own message elsewhere never marks unread.
    r.event(new_message("C1", msg(D, ME, "from my phone")));
    r.send(Command::OpenChannel("D1".into()));
    r.until(|v| v.selected.as_deref() == Some("D1")).await;
    r.event(new_message("C1", msg(E, ME, "again")));
    r.settle().await;
    assert!(!row(&r.core.view(), "C1").unread);
}

#[tokio::test(start_paused = true)]
async fn dm_message_counts_as_mention() {
    let (f, gw) = fake();
    let r = start(f, gw).await;
    r.event(new_message("D1", msg(C, "U1", "ping")));
    r.event(new_message("G1", msg(C, "U2", "group ping")));
    r.event(new_message("G1", msg(D, "U1", "and again")));
    let v = r
        .until(|v| row(v, "D1").mentions == 1 && row(v, "G1").mentions == 2)
        .await;
    assert!(row(&v, "D1").unread && row(&v, "G1").unread);
    // Your own message in a DM never counts.
    r.event(new_message("D1", msg(D, ME, "pong")));
    r.settle().await;
    assert_eq!(row(&r.core.view(), "D1").mentions, 1);
}

#[tokio::test(start_paused = true)]
async fn channel_message_with_self_mention_counts_mention() {
    let (f, gw) = fake();
    let r = start(f, gw).await;
    let texts = [
        ("1700000301.000100", "hey <@U0> look"),
        ("1700000302.000100", "<@U0|me> labelled"),
        ("1700000303.000100", "<!channel> all"),
        ("1700000304.000100", "<!here> here"),
        ("1700000305.000100", "<!everyone|everyone> everyone"),
        // None of these count.
        ("1700000306.000100", "<@U01> someone else"),
        ("1700000307.000100", "plain text @U0 <!subteam^S1>"),
    ];
    for (ts, text) in texts {
        r.event(new_message("C2", msg(ts, "U1", text)));
    }
    r.settle().await;
    assert_eq!(row(&r.core.view(), "C2").mentions, 5);
    // Your own message never counts, mention or not.
    r.event(new_message(
        "C2",
        msg("1700000308.000100", ME, "<!here> me"),
    ));
    r.settle().await;
    assert_eq!(row(&r.core.view(), "C2").mentions, 5);
}

fn send_text(channel: &str, text: &str) -> Command {
    Command::Send {
        channel: channel.into(),
        thread_ts: None,
        text: text.into(),
        broadcast: false,
    }
}

fn own_rows(v: &ViewState, text: &str) -> usize {
    texts(&v.messages).iter().filter(|t| *t == text).count()
}

#[tokio::test(start_paused = true)]
async fn own_echo_before_response_does_not_duplicate() {
    let (mut f, gw) = fake();
    let gate = Arc::new(Semaphore::new(0));
    f.post_gate = Some(gate.clone());
    let r = start(f, gw).await;
    r.open("C1", 2).await;
    r.send(send_text("C1", "hello"));
    let v = r.until(|v| v.messages.len() == 3).await;
    assert_eq!(v.messages[2].send_state, SendState::Pending);

    // The echo arrives while chat.postMessage has not answered.
    r.event(new_message("C1", msg(&posted_ts(0), ME, "hello")));
    let v = r
        .until(|v| v.messages.last().is_some_and(|m| m.ts == posted_ts(0)))
        .await;
    assert_eq!(own_rows(&v, "hello"), 1, "{:?}", texts(&v.messages));
    assert_eq!(v.messages.last().unwrap().send_state, SendState::Sent);

    gate.add_permits(1);
    r.settle().await;
    let v = r.core.view();
    assert_eq!(own_rows(&v, "hello"), 1, "{:?}", texts(&v.messages));
    assert_eq!(v.messages.len(), 3);
    assert!(v.messages.iter().all(|m| m.send_state == SendState::Sent));
    assert_eq!(v.last_own_ts.as_deref(), Some(posted_ts(0).as_str()));
}

#[tokio::test(start_paused = true)]
async fn own_echo_after_response_does_not_duplicate() {
    let (f, gw) = fake();
    let r = start(f, gw).await;
    r.open("C1", 2).await;
    r.send(send_text("C1", "hello"));
    r.until(|v| {
        v.messages.len() == 3 && v.messages.iter().all(|m| m.send_state == SendState::Sent)
    })
    .await;
    r.event(new_message("C1", msg(&posted_ts(0), ME, "hello")));
    r.settle().await;
    let v = r.core.view();
    assert_eq!(v.messages.len(), 3);
    assert_eq!(own_rows(&v, "hello"), 1);
    assert!(!row(&v, "C1").unread);
}

#[tokio::test(start_paused = true)]
async fn thread_reply_without_broadcast_does_not_mark_channel_unread() {
    let (f, gw) = fake();
    let r = start(f, gw).await;
    r.event(new_message("C2", reply(C, A, "U1", "in a thread <@U0>")));
    r.settle().await;
    let v = r.core.view();
    assert!(!row(&v, "C2").unread);
    assert_eq!(row(&v, "C2").mentions, 0);
    // A reply also sent to the channel does.
    let mut b = reply(D, A, "U1", "also here");
    b.subtype = Some("thread_broadcast".into());
    r.event(new_message("C2", b));
    r.until(|v| row(v, "C2").unread).await;
}

#[tokio::test(start_paused = true)]
async fn message_in_open_viewed_conversation_does_not_count_mention() {
    let (f, gw) = fake();
    let calls = f.calls.clone();
    let r = start(f, gw).await;
    r.open("D1", 1).await;
    r.send(Command::ViewedLatest {
        channel: "D1".into(),
    });
    r.event(new_message("D1", msg(C, "U1", "while you watch")));
    let v = r.until(|v| v.messages.len() == 2).await;
    assert_eq!(row(&v, "D1").mentions, 0);
    assert!(!row(&v, "D1").unread);
    // Viewing the new latest marks it read after the delay (D9).
    r.send(Command::ViewedLatest {
        channel: "D1".into(),
    });
    tokio::time::sleep(Duration::from_millis(1100)).await;
    assert!(calls.lock().unwrap().contains(&format!("mark D1 {C}")));

    // Not at the latest: the user never viewed D, so E counts.
    r.event(new_message("D1", msg(D, "U1", "one")));
    r.until(|v| v.messages.len() == 3).await;
    r.event(new_message("D1", msg(E, "U1", "two")));
    let v = r.until(|v| v.messages.len() == 4).await;
    assert_eq!(row(&v, "D1").mentions, 1);
    assert!(row(&v, "D1").unread);
}

#[tokio::test(start_paused = true)]
async fn scrolled_away_message_counts_mention_and_no_auto_mark() {
    let (f, gw) = fake();
    let calls = f.calls.clone();
    let r = start(f, gw).await;
    r.open("D1", 1).await;
    r.send(Command::ViewedLatest {
        channel: "D1".into(),
    });
    r.send(Command::ScrolledAway {
        channel: "D1".into(),
    });
    r.event(new_message("D1", msg(C, "U1", "while you read older")));
    let v = r.until(|v| v.messages.len() == 2).await;
    assert_eq!(row(&v, "D1").mentions, 1);
    assert!(row(&v, "D1").unread);
    tokio::time::sleep(Duration::from_millis(1100)).await;
    assert!(!calls.lock().unwrap().iter().any(|c| c.starts_with("mark")));

    // Leaving the bottom within the viewing delay cancels the waiting mark (D9).
    r.send(Command::ViewedLatest {
        channel: "D1".into(),
    });
    r.settle().await;
    r.send(Command::ScrolledAway {
        channel: "D1".into(),
    });
    tokio::time::sleep(Duration::from_millis(1100)).await;
    assert!(!calls.lock().unwrap().iter().any(|c| c.starts_with("mark")));
    assert!(row(&r.core.view(), "D1").unread);
}

#[tokio::test(start_paused = true)]
async fn reconnect_refetch_keeps_older_pages_and_local_rows() {
    let (mut f, gw) = fake();
    f.history.lock().unwrap().insert(
        "C1".into(),
        page(&[(C, "U1", "three"), (D, "U2", "four")], true),
    );
    f.older.insert(
        ("C1".into(), C.into()),
        page(&[(A, "U1", "one"), (B, "U2", "two")], false),
    );
    f.post_fails = true;
    let history = f.history.clone();
    let r = start(f, gw).await;
    r.open("C1", 2).await;
    r.send(Command::LoadOlder);
    r.until(|v| v.messages.len() == 4).await;
    r.send(send_text("C1", "unsent"));
    r.until(|v| v.messages.last().unwrap().send_state == SendState::Failed)
        .await;

    // Missed while offline: E. The latest page reaches the shown rows.
    history.lock().unwrap().insert(
        "C1".into(),
        page(
            &[(C, "U1", "three"), (D, "U2", "four"), (E, "U1", "five")],
            true,
        ),
    );
    r.gateway(GatewayEvent::Disconnected {
        retry_in: Duration::from_secs(1),
    });
    r.gateway(GatewayEvent::Connected);
    let v = r.until(|v| v.messages.len() == 6).await;
    assert_eq!(
        texts(&v.messages),
        ["one", "two", "three", "four", "five", "unsent"]
    );
    assert_eq!(v.messages[5].send_state, SendState::Failed);
    assert!(!v.has_older);
}

#[tokio::test(start_paused = true)]
async fn message_changed_updates_row() {
    let (f, gw) = fake();
    let r = start(f, gw).await;
    r.open("C1", 2).await;
    let mut m = msg(A, "U1", "one, edited");
    m.edited = true;
    r.event(Event::MessageChanged {
        channel: "C1".into(),
        message: m,
    });
    let v = r.until(|v| v.messages[0].edited).await;
    assert_eq!(texts(&v.messages), ["one, edited", "two"]);
}

/// A store-backed core with message `A` in C1 holding one file `F1`.
async fn with_file(tag: &str) -> (Run, std::path::PathBuf) {
    let path = std::env::temp_dir().join(format!(
        "rusty-slack-rt-{tag}-{}.sqlite",
        std::process::id()
    ));
    let _ = std::fs::remove_file(&path);
    let store = Store::open(&path).unwrap();
    store
        .put_workspace(&WorkspaceRecord {
            team_id: "T1".into(),
            team_name: "Acme".into(),
            team_url: "https://acme.slack.com/".into(),
            self_user_id: ME.into(),
            icon_url: None,
        })
        .unwrap();
    let (f, gw) = fake();
    let mut parent = msg(A, "U1", "one");
    parent.files = Some(vec![slack_api::File {
        id: "F1".into(),
        name: Some("spec.pdf".into()),
        mimetype: Some("application/pdf".into()),
        ..slack_api::File::default()
    }]);
    f.history.lock().unwrap().insert(
        "C1".into(),
        HistoryPage {
            messages: vec![msg(B, "U2", "two"), parent],
            has_more: false,
            next_cursor: None,
        },
    );
    let r = start_on(store, f, gw).await;
    let v = r.open("C1", 2).await;
    assert_eq!(v.messages[0].files.len(), 1);
    (r, path)
}

/// `message_replied` carries a partial parent without its files.
#[tokio::test(start_paused = true)]
async fn message_replied_keeps_files() {
    let (r, path) = with_file("files").await;
    let mut replied = msg(A, "U1", "one");
    replied.thread_ts = Some(A.into());
    replied.reply_count = 2;
    replied.latest_reply = Some(C.into());
    r.event(Event::MessageChanged {
        channel: "C1".into(),
        message: replied,
    });
    let v = r.until(|v| v.messages[0].reply_count == 2).await;
    assert_eq!(v.messages[0].files.len(), 1);
    r.settle().await;
    let check = Store::open(&path).unwrap();
    assert_eq!(check.latest_messages("C1", 10).unwrap()[0].files.len(), 1);
    drop(r);
    let _ = std::fs::remove_file(&path);
}

/// Deleting the only file sends `files: [tombstone]`, which parses as an empty list.
#[tokio::test(start_paused = true)]
async fn deleted_only_file_clears_files() {
    let (r, path) = with_file("files-del").await;
    let mut changed = msg(A, "U1", "one");
    changed.edited = true;
    changed.files = Some(Vec::new());
    r.event(Event::MessageChanged {
        channel: "C1".into(),
        message: changed,
    });
    let v = r.until(|v| v.messages[0].edited).await;
    assert!(v.messages[0].files.is_empty());
    r.settle().await;
    let check = Store::open(&path).unwrap();
    assert!(check.latest_messages("C1", 10).unwrap()[0].files.is_empty());
    drop(r);
    let _ = std::fs::remove_file(&path);
}

#[tokio::test(start_paused = true)]
async fn message_deleted_removes_row() {
    let (f, gw) = fake();
    let r = start(f, gw).await;
    r.open("C1", 2).await;
    r.event(Event::MessageDeleted {
        channel: "C1".into(),
        ts: A.into(),
    });
    let v = r.until(|v| v.messages.len() == 1).await;
    assert_eq!(texts(&v.messages), ["two"]);
}

#[tokio::test(start_paused = true)]
async fn reaction_events_update_counts_and_mine() {
    let (f, gw) = fake();
    let r = start(f, gw).await;
    r.open("C1", 2).await;
    let react = |user: &str, add: bool| {
        let (channel, ts, name, user) = ("C1".into(), A.into(), "+1".into(), user.into());
        if add {
            Event::ReactionAdded {
                channel,
                ts,
                name,
                user,
            }
        } else {
            Event::ReactionRemoved {
                channel,
                ts,
                name,
                user,
            }
        }
    };
    r.event(react("U1", true));
    let v = r.until(|v| !v.messages[0].reactions.is_empty()).await;
    assert_eq!(v.messages[0].reactions[0].count, 1);
    assert!(!v.messages[0].reactions[0].mine);

    r.event(react(ME, true));
    let v = r.until(|v| v.messages[0].reactions[0].count == 2).await;
    assert!(v.messages[0].reactions[0].mine);
    // The same event twice counts once.
    r.event(react(ME, true));
    r.settle().await;
    assert_eq!(r.core.view().messages[0].reactions[0].count, 2);

    r.event(react(ME, false));
    let v = r.until(|v| v.messages[0].reactions[0].count == 1).await;
    assert!(!v.messages[0].reactions[0].mine);
    r.event(react("U1", false));
    r.until(|v| v.messages[0].reactions.is_empty()).await;

    // Your own toggle and its echo count once.
    r.send(Command::ToggleReaction {
        channel: "C1".into(),
        ts: A.into(),
        name: "eyes".into(),
    });
    r.event(Event::ReactionAdded {
        channel: "C1".into(),
        ts: A.into(),
        name: "eyes".into(),
        user: ME.into(),
    });
    r.settle().await;
    let v = r.core.view();
    assert_eq!(v.messages[0].reactions.len(), 1);
    assert_eq!(v.messages[0].reactions[0].count, 1);
    assert!(v.messages[0].reactions[0].mine);
}

#[tokio::test(start_paused = true)]
async fn marked_event_clears_unread_from_another_client() {
    let (f, gw) = fake();
    let r = start(f, gw).await;
    r.event(new_message("D1", msg(C, "U1", "ping")));
    r.until(|v| row(v, "D1").mentions == 1).await;
    r.event(Event::Marked {
        channel: "D1".into(),
        ts: C.into(),
        unread_count: Some(0),
        mention_count: Some(0),
    });
    let v = r.until(|v| !row(v, "D1").unread).await;
    assert_eq!(row(&v, "D1").mentions, 0);

    // Without counts: unread while the latest is newer than the cursor.
    r.event(new_message("C2", msg(D, "U1", "<!here> two")));
    r.event(new_message("C2", msg(E, "U1", "three")));
    r.until(|v| row(v, "C2").mentions == 1).await;
    r.event(Event::Marked {
        channel: "C2".into(),
        ts: D.into(),
        unread_count: None,
        mention_count: None,
    });
    r.settle().await;
    assert!(row(&r.core.view(), "C2").unread);
    r.event(Event::Marked {
        channel: "C2".into(),
        ts: E.into(),
        unread_count: None,
        mention_count: None,
    });
    let v = r.until(|v| !row(v, "C2").unread).await;
    assert_eq!(row(&v, "C2").mentions, 0);
}

#[tokio::test(start_paused = true)]
async fn joined_adds_conversation_left_removes_it() {
    let (f, gw) = fake();
    f.history
        .lock()
        .unwrap()
        .insert("C3".into(), page(&[(A, "U1", "welcome")], false));
    let r = start(f, gw).await;
    r.event(Event::Joined {
        conversation: api_conv("C3", "design", ApiKind::Channel, None),
    });
    let v = r.until(|v| has_row(v, "C3")).await;
    assert_eq!(row(&v, "C3").name, "design");

    r.open("C3", 1).await;
    r.send(Command::OpenThread {
        channel: "C3".into(),
        ts: A.into(),
    });
    r.until(|v| v.thread.is_some()).await;
    r.event(Event::Left {
        channel: "C3".into(),
    });
    let v = r.until(|v| !has_row(v, "C3")).await;
    assert_eq!(v.selected, None);
    assert!(v.messages.is_empty());
    assert!(v.thread.is_none());
    assert_eq!(v.channel_title, "");

    // Left elsewhere keeps the open conversation.
    r.open("C1", 2).await;
    r.event(Event::Left {
        channel: "C2".into(),
    });
    let v = r.until(|v| !has_row(v, "C2")).await;
    assert_eq!(v.selected.as_deref(), Some("C1"));
}

fn thread_page(root: (&str, &str), replies: &[(&str, &str)]) -> HistoryPage {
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

#[tokio::test(start_paused = true)]
async fn thread_reply_updates_open_thread_and_parent_count() {
    let (f, gw) = fake();
    let mut parent = msg(A, "U1", "one");
    parent.thread_ts = Some(A.into());
    parent.reply_count = 1;
    parent.latest_reply = Some("1700000150.000100".into());
    f.history.lock().unwrap().insert(
        "C1".into(),
        HistoryPage {
            messages: vec![msg(B, "U2", "two"), parent],
            has_more: false,
            next_cursor: None,
        },
    );
    f.threads.lock().unwrap().insert(
        A.into(),
        thread_page((A, "one"), &[("1700000150.000100", "r1")]),
    );
    let r = start(f, gw).await;
    r.open("C1", 2).await;
    r.send(Command::OpenThread {
        channel: "C1".into(),
        ts: A.into(),
    });
    r.until(|v| v.thread.as_ref().is_some_and(|t| t.rows.len() == 2))
        .await;

    r.event(new_message("C1", reply(C, A, "U2", "r2")));
    let v = r
        .until(|v| v.thread.as_ref().is_some_and(|t| t.rows.len() == 3))
        .await;
    let t = v.thread.as_ref().unwrap();
    assert_eq!(texts(&t.rows), ["one", "r1", "r2"]);
    assert_eq!(t.rows[0].reply_count, 2);
    assert_eq!(v.messages[0].reply_count, 2);
    assert_eq!(
        texts(&v.messages),
        ["one", "two"],
        "a reply stays in the thread"
    );

    // The same reply again (a second delivery) counts once.
    r.event(new_message("C1", reply(C, A, "U2", "r2")));
    r.settle().await;
    let v = r.core.view();
    assert_eq!(v.messages[0].reply_count, 2);
    assert_eq!(v.thread.as_ref().unwrap().rows.len(), 3);
}

#[tokio::test(start_paused = true)]
async fn reconnect_refetches_counts_and_open_history() {
    let (f, gw) = fake();
    f.threads
        .lock()
        .unwrap()
        .insert(A.into(), thread_page((A, "one"), &[(C, "r1")]));
    let calls = f.calls.clone();
    let counts_now = f.counts.clone();
    let history = f.history.clone();
    let r = start(f, gw).await;
    r.open("C1", 2).await;
    r.send(Command::OpenThread {
        channel: "C1".into(),
        ts: A.into(),
    });
    r.until(|v| v.thread.as_ref().is_some_and(|t| t.rows.len() == 2))
        .await;

    *counts_now.lock().unwrap() = counts(&[("C2", true, 4, E, B)]);
    history.lock().unwrap().insert(
        "C1".into(),
        page(
            &[(A, "U1", "one"), (B, "U2", "two"), (D, "U1", "missed")],
            false,
        ),
    );
    calls.lock().unwrap().clear();
    r.gateway(GatewayEvent::Disconnected {
        retry_in: Duration::from_secs(1),
    });
    r.gateway(GatewayEvent::Connected);
    let v = r
        .until(|v| row(v, "C2").mentions == 4 && v.messages.len() == 3)
        .await;
    assert!(row(&v, "C2").unread);
    assert_eq!(texts(&v.messages), ["one", "two", "missed"]);
    let calls = calls.lock().unwrap().clone();
    for want in ["counts", "history C1", &format!("replies C1 {A}")] {
        assert!(calls.iter().any(|c| c == want), "{want} not in {calls:?}");
    }
}

#[tokio::test(start_paused = true)]
async fn connecting_banner_after_three_seconds_offline() {
    let (f, gw) = fake();
    let n = Arc::new(Notify::new());
    let notify = n.clone();
    let core = Core::start_in_runtime(
        store_with_workspace(),
        f,
        chrono_tz::Europe::Brussels,
        MediaOptions::default(),
        move || notify.notify_one(),
    );
    let r = Run { core, n, gw };
    let ms = |n| tokio::time::sleep(Duration::from_millis(n));
    // Not connected yet at start.
    ms(2900).await;
    assert!(!r.core.view().connecting_banner);
    ms(200).await;
    assert!(r.core.view().connecting_banner);
    r.gateway(GatewayEvent::Connected);
    r.until(|v| !v.connecting_banner).await;

    r.gateway(GatewayEvent::Disconnected {
        retry_in: Duration::from_secs(1),
    });
    ms(1000).await;
    // Retries do not restart the 3 s.
    r.gateway(GatewayEvent::Disconnected {
        retry_in: Duration::from_secs(2),
    });
    ms(1900).await;
    assert!(!r.core.view().connecting_banner);
    ms(200).await;
    assert!(r.core.view().connecting_banner);

    // Back within 3 s: no banner.
    r.gateway(GatewayEvent::Connected);
    r.until(|v| !v.connecting_banner).await;
    r.gateway(GatewayEvent::Disconnected {
        retry_in: Duration::from_secs(1),
    });
    ms(2000).await;
    r.gateway(GatewayEvent::Connected);
    ms(5000).await;
    assert!(!r.core.view().connecting_banner);
}

#[tokio::test(start_paused = true)]
async fn auth_failure_signs_out() {
    let (f, gw) = fake();
    let r = start(f, gw).await;
    r.gateway(GatewayEvent::AuthFailed);
    let v = r
        .until(|v| v.status == Status::SignedOut { by_user: false })
        .await;
    assert!(!v.connecting_banner);
    // The realtime stream is shut down.
    r.settle().await;
    assert!(r.gw.is_closed());
}

#[tokio::test(start_paused = true)]
async fn events_are_written_to_store() {
    let path = std::env::temp_dir().join(format!("rusty-slack-rt-{}.sqlite", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let store = Store::open(&path).unwrap();
    store
        .put_workspace(&WorkspaceRecord {
            team_id: "T1".into(),
            team_name: "Acme".into(),
            team_url: "https://acme.slack.com/".into(),
            self_user_id: ME.into(),
            icon_url: None,
        })
        .unwrap();
    let (f, gw) = fake();
    let r = start_on(store, f, gw).await;
    r.open("C1", 2).await;
    r.event(new_message("C1", msg(C, "U1", "three")));
    let mut edit = msg(B, "U2", "two, edited");
    edit.edited = true;
    r.event(Event::MessageChanged {
        channel: "C1".into(),
        message: edit,
    });
    r.event(Event::MessageDeleted {
        channel: "C1".into(),
        ts: A.into(),
    });
    r.event(Event::ReactionAdded {
        channel: "C1".into(),
        ts: C.into(),
        name: "wave".into(),
        user: "U2".into(),
    });
    r.event(new_message("C2", msg(D, "U1", "<!here> elsewhere")));
    r.event(Event::Joined {
        conversation: api_conv("C3", "design", ApiKind::Channel, None),
    });
    r.event(Event::Marked {
        channel: "D1".into(),
        ts: C.into(),
        unread_count: Some(0),
        mention_count: Some(0),
    });
    r.until(|v| has_row(v, "C3") && row(v, "C2").unread).await;
    r.settle().await;

    let check = Store::open(&path).unwrap();
    let msgs = check.latest_messages("C1", 10).unwrap();
    let got: Vec<(&str, &str, bool)> = msgs
        .iter()
        .map(|m| (m.ts.as_str(), m.text.as_str(), m.edited))
        .collect();
    assert_eq!(got, [(B, "two, edited", true), (C, "three", false)]);
    assert_eq!(msgs[1].reactions[0].name, "wave");
    assert_eq!(
        check.latest_messages("C2", 10).unwrap()[0].text,
        "<!here> elsewhere"
    );
    let convs = check.conversations().unwrap();
    let conv = |id: &str| convs.iter().find(|c| c.id == id).unwrap().clone();
    assert!(conv("C2").unread);
    assert_eq!(conv("C2").mentions, 1);
    assert_eq!(conv("C3").name, "design");
    assert_eq!(conv("D1").last_read.as_deref(), Some(C));
    drop(r);
    let _ = std::fs::remove_file(&path);
}

#[tokio::test(start_paused = true)]
async fn user_change_updates_name() {
    let path = std::env::temp_dir().join(format!("rusty-slack-uc-{}.sqlite", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let store = Store::open(&path).unwrap();
    store
        .put_workspace(&WorkspaceRecord {
            team_id: "T1".into(),
            team_name: "Acme".into(),
            team_url: "https://acme.slack.com/".into(),
            self_user_id: ME.into(),
            icon_url: None,
        })
        .unwrap();
    let (f, gw) = fake();
    let r = start_on(store, f, gw).await;
    let v = r.open("C1", 2).await;
    assert_eq!(v.messages[0].author, "Peer U1");
    r.settle().await;

    let mut changed = user_of("U1", "Alice");
    changed.avatar_url = Some("https://avatars.example/U1.png".into());
    r.event(Event::UserChange(changed));
    let v = r.until(|v| v.messages[0].author == "Alice").await;
    assert_eq!(v.messages[0].author, "Alice");
    r.settle().await;

    let check = Store::open(&path).unwrap();
    let u = check.users(&["U1".to_string()]).unwrap();
    assert_eq!(u[0].display_name, "Alice");
    assert_eq!(
        u[0].avatar_url.as_deref(),
        Some("https://avatars.example/U1.png")
    );
    drop(r);
    let _ = std::fs::remove_file(&path);
}

/// A store file holding the workspace, under a name unique to `tag` and this process.
fn file_store(tag: &str) -> (std::path::PathBuf, Store) {
    let path =
        std::env::temp_dir().join(format!("rusty-slack-{tag}-{}.sqlite", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let store = Store::open(&path).unwrap();
    store
        .put_workspace(&WorkspaceRecord {
            team_id: "T1".into(),
            team_name: "Acme".into(),
            team_url: "https://acme.slack.com/".into(),
            self_user_id: ME.into(),
            icon_url: None,
        })
        .unwrap();
    (path, store)
}

/// Sends a known user's change and waits for it to show: every event sent before is handled.
async fn barrier(r: &Run) {
    r.event(Event::UserChange(user_of("U2", "Bob")));
    r.until(|v| v.messages.get(1).is_some_and(|m| m.author == "Bob"))
        .await;
}

#[tokio::test]
async fn user_change_without_handle_keeps_cached_name() {
    let (path, store) = file_store("uc-bare");
    let (f, gw) = fake();
    let r = start_on(store, f, gw).await;
    r.open("C1", 2).await;
    r.settle().await;

    let mut bare = user_of("U1", "");
    bare.name = String::new();
    bare.display_name = None;
    r.event(Event::UserChange(bare));
    barrier(&r).await;
    assert_eq!(r.core.view().messages[0].author, "Peer U1");

    let u = Store::open(&path)
        .unwrap()
        .users(&["U1".to_string()])
        .unwrap();
    assert_eq!(u[0].display_name, "Peer U1");
    drop(r);
    let _ = std::fs::remove_file(&path);
}

#[tokio::test]
async fn user_change_of_unknown_user_not_stored() {
    let (path, store) = file_store("uc-unknown");
    let (f, gw) = fake();
    let r = start_on(store, f, gw).await;
    r.open("C1", 2).await;
    r.settle().await;

    r.event(Event::UserChange(user_of("U9", "Stranger")));
    barrier(&r).await;

    let check = Store::open(&path).unwrap();
    assert!(check.users(&["U9".to_string()]).unwrap().is_empty());
    drop(r);
    let _ = std::fs::remove_file(&path);
}

/// Holds every call behind `gate` from now on.
fn hold(gate: &Gate) {
    *gate.lock().unwrap() = Some(Arc::new(Semaphore::new(0)));
}

/// Lets held calls go and stops holding.
fn release(gate: &Gate) {
    if let Some(s) = gate.lock().unwrap().take() {
        s.add_permits(100);
    }
}

/// Waits until the fake recorded `want`.
async fn called(r: &Run, calls: &Arc<Mutex<Vec<String>>>, want: &str) {
    for _ in 0..200 {
        if calls.lock().unwrap().iter().any(|c| c == want) {
            return;
        }
        r.settle().await;
    }
    panic!("{want} never called: {:?}", calls.lock().unwrap());
}

async fn reconnect(r: &Run) {
    r.gateway(GatewayEvent::Disconnected {
        retry_in: Duration::from_secs(1),
    });
    r.gateway(GatewayEvent::Connected);
}

/// Opens `id` again with its refetch held: the view shows what the cache holds.
async fn cached_rows(r: &Run, gate: &Gate, id: &str) -> Vec<String> {
    r.open("C2", 0).await;
    hold(gate);
    r.send(Command::OpenChannel(id.into()));
    let v = r.until(|v| v.selected.as_deref() == Some(id)).await;
    release(gate);
    texts(&v.messages)
}

#[tokio::test(start_paused = true)]
async fn refetch_keeps_message_arriving_during_fetch() {
    let (f, gw) = fake();
    let (calls, gate) = (f.calls.clone(), f.history_gate.clone());
    let r = start(f, gw).await;
    r.open("C1", 2).await;
    hold(&gate);
    calls.lock().unwrap().clear();
    reconnect(&r).await;
    called(&r, &calls, "history C1").await;

    // Slack's page, already read, lacks it.
    r.event(new_message("C1", msg(C, "U1", "three")));
    r.until(|v| v.messages.len() == 3).await;
    release(&gate);
    r.settle().await;
    assert_eq!(texts(&r.core.view().messages), ["one", "two", "three"]);
    assert_eq!(cached_rows(&r, &gate, "C1").await, ["one", "two", "three"]);
}

#[tokio::test(start_paused = true)]
async fn refetch_keeps_own_post_during_fetch() {
    let (f, gw) = fake();
    let (calls, gate) = (f.calls.clone(), f.history_gate.clone());
    let r = start(f, gw).await;
    r.open("C1", 2).await;
    hold(&gate);
    calls.lock().unwrap().clear();
    r.send(Command::Refresh);
    called(&r, &calls, "history C1").await;

    r.send(send_text("C1", "sent now"));
    r.until(|v| {
        v.messages.len() == 3 && v.messages.iter().all(|m| m.send_state == SendState::Sent)
    })
    .await;
    release(&gate);
    r.settle().await;
    assert_eq!(texts(&r.core.view().messages), ["one", "two", "sent now"]);
    assert_eq!(
        cached_rows(&r, &gate, "C1").await,
        ["one", "two", "sent now"]
    );
}

fn thread_rows(v: &ViewState) -> Vec<String> {
    texts(&v.thread.as_ref().expect("a thread").rows)
}

#[tokio::test(start_paused = true)]
async fn thread_refetch_keeps_reply_arriving_during_fetch() {
    let (f, gw) = fake();
    f.threads.lock().unwrap().insert(
        A.into(),
        thread_page((A, "one"), &[("1700000150.000100", "r1")]),
    );
    let (calls, gate) = (f.calls.clone(), f.replies_gate.clone());
    let r = start(f, gw).await;
    r.open("C1", 2).await;
    let open_thread = || Command::OpenThread {
        channel: "C1".into(),
        ts: A.into(),
    };
    r.send(open_thread());
    r.until(|v| v.thread.as_ref().is_some_and(|t| t.rows.len() == 2))
        .await;
    hold(&gate);
    calls.lock().unwrap().clear();
    reconnect(&r).await;
    called(&r, &calls, &format!("replies C1 {A}")).await;

    r.event(new_message("C1", reply(C, A, "U2", "r2")));
    r.until(|v| v.thread.as_ref().is_some_and(|t| t.rows.len() == 3))
        .await;
    release(&gate);
    r.settle().await;
    assert_eq!(thread_rows(&r.core.view()), ["one", "r1", "r2"]);

    // Stored too: reopened with the refetch held, the cache shows it.
    r.send(Command::CloseThread);
    r.until(|v| v.thread.is_none()).await;
    hold(&gate);
    r.send(open_thread());
    let v = r.until(|v| v.thread.is_some()).await;
    release(&gate);
    assert_eq!(thread_rows(&v), ["one", "r1", "r2"]);
}

#[tokio::test(start_paused = true)]
async fn late_echo_with_two_in_flight_keeps_second_pending_and_its_failure() {
    let (mut f, gw) = fake();
    let gate = Arc::new(Semaphore::new(0));
    f.post_gate = Some(gate.clone());
    f.post_fail_texts.lock().unwrap().insert("second".into());
    let r = start(f, gw).await;
    r.open("C1", 2).await;
    r.send(send_text("C1", "first"));
    r.send(send_text("C1", "second"));
    r.until(|v| v.messages.len() == 4).await;

    // "first" is answered; its echo comes after the answer.
    gate.add_permits(1);
    r.until(|v| v.messages.iter().any(|m| m.ts == posted_ts(0)))
        .await;
    r.event(new_message("C1", msg(&posted_ts(0), ME, "first")));
    r.settle().await;
    let v = r.core.view();
    assert_eq!(texts(&v.messages), ["one", "two", "first", "second"]);
    assert_eq!(v.messages[3].send_state, SendState::Pending);

    // "second" fails: its text stays.
    gate.add_permits(1);
    let v = r
        .until(|v| v.messages.last().unwrap().send_state == SendState::Failed)
        .await;
    assert_eq!(texts(&v.messages), ["one", "two", "first", "second"]);
}

#[tokio::test(start_paused = true)]
async fn early_echo_with_rewritten_text_hides_pending_row() {
    let (mut f, gw) = fake();
    let gate = Arc::new(Semaphore::new(0));
    f.post_gate = Some(gate.clone());
    let sent = "see https://example.com";
    f.post_fail_texts.lock().unwrap().insert(sent.into());
    let r = start(f, gw).await;
    r.open("C1", 2).await;
    r.send(send_text("C1", sent));
    r.until(|v| v.messages.len() == 3).await;

    // Slack auto-links the URL in the echo, before chat.postMessage answers.
    r.event(new_message(
        "C1",
        msg(&posted_ts(0), ME, "see <https://example.com>"),
    ));
    let v = r
        .until(|v| v.messages.last().is_some_and(|m| m.ts == posted_ts(0)))
        .await;
    assert_eq!(v.messages.len(), 3);

    // The answer is lost: no failed row beside the real message, nothing to retry.
    gate.add_permits(1);
    r.settle().await;
    let v = r.core.view();
    assert_eq!(v.messages.len(), 3);
    assert!(v.messages.iter().all(|m| m.send_state == SendState::Sent));
}

#[tokio::test(start_paused = true)]
async fn fallback_echo_then_failure_shows_failed_row() {
    let (mut f, gw) = fake();
    let gate = Arc::new(Semaphore::new(0));
    f.post_gate = Some(gate.clone());
    f.post_fail_texts.lock().unwrap().insert("from here".into());
    let r = start(f, gw).await;
    r.open("C1", 2).await;
    r.send(send_text("C1", "from here"));
    r.until(|v| v.messages.len() == 3).await;

    // An own message sent from the phone arrives while the send is pending.
    r.event(new_message("C1", msg(&posted_ts(5), ME, "from my phone")));
    r.until(|v| v.messages.iter().any(|m| m.ts == posted_ts(5)))
        .await;

    // The send fails: its text stays, beside the phone message.
    gate.add_permits(1);
    let v = r
        .until(|v| v.messages.iter().any(|m| m.send_state == SendState::Failed))
        .await;
    assert_eq!(
        texts(&v.messages),
        ["one", "two", "from my phone", "from here"]
    );
    assert_eq!(v.messages[2].ts, posted_ts(5));
    assert_eq!(v.messages[2].send_state, SendState::Sent);
    assert_eq!(v.messages[3].send_state, SendState::Failed);
}

#[tokio::test(start_paused = true)]
async fn own_echo_upgrades_fallback_match_then_failure_drops_row() {
    let (mut f, gw) = fake();
    let gate = Arc::new(Semaphore::new(0));
    f.post_gate = Some(gate.clone());
    f.post_fail_texts.lock().unwrap().insert("a".into());
    let r = start(f, gw).await;
    r.open("C1", 2).await;
    r.send(send_text("C1", "a"));
    r.until(|v| v.messages.len() == 3).await;

    // A phone message takes the pending row by fallback, then the send's own echo arrives.
    r.event(new_message("C1", msg(&posted_ts(5), ME, "p")));
    r.until(|v| v.messages.iter().any(|m| m.ts == posted_ts(5)))
        .await;
    r.event(new_message("C1", msg(&posted_ts(6), ME, "a")));
    r.until(|v| v.messages.iter().any(|m| m.ts == posted_ts(6)))
        .await;

    // The answer is lost after Slack took it: one "a", nothing to retry.
    gate.add_permits(1);
    r.settle().await;
    let v = r.core.view();
    assert_eq!(texts(&v.messages), ["one", "two", "p", "a"]);
    assert!(v.messages.iter().all(|m| m.send_state == SendState::Sent));
}

#[tokio::test(start_paused = true)]
async fn same_text_sends_second_echo_does_not_hide_first_failure() {
    let (mut f, gw) = fake();
    let gates = [Arc::new(Semaphore::new(0)), Arc::new(Semaphore::new(0))];
    f.post_call_gates = gates.to_vec();
    f.post_fail_calls.insert(0);
    let r = start(f, gw).await;
    r.open("C1", 2).await;
    r.send(send_text("C1", "x"));
    r.send(send_text("C1", "x"));
    r.until(|v| v.messages.len() == 4).await;

    // The second send's echo comes first and takes the first row by text.
    r.event(new_message("C1", msg(&posted_ts(0), ME, "x")));
    r.until(|v| v.messages.iter().any(|m| m.ts == posted_ts(0)))
        .await;

    // The second send is answered, then the first really fails: its text stays.
    gates[1].add_permits(1);
    r.settle().await;
    gates[0].add_permits(1);
    let v = r
        .until(|v| v.messages.iter().any(|m| m.send_state == SendState::Failed))
        .await;
    assert_eq!(texts(&v.messages), ["one", "two", "x", "x"]);
    assert_eq!(v.messages[2].ts, posted_ts(0));
    assert_eq!(v.messages[2].send_state, SendState::Sent);
    assert_eq!(v.messages[3].send_state, SendState::Failed);
}

#[tokio::test(start_paused = true)]
async fn echo_after_failure_clears_failed_row() {
    let (f, gw) = fake();
    f.post_fail_texts.lock().unwrap().insert("lost".into());
    let r = start(f, gw).await;
    r.open("C1", 2).await;
    r.send(send_text("C1", "lost"));
    r.until(|v| v.messages.iter().any(|m| m.send_state == SendState::Failed))
        .await;

    // Slack took it after all: its echo replaces the failed row, nothing to retry.
    r.event(new_message("C1", msg(&posted_ts(5), ME, "lost")));
    r.until(|v| v.messages.iter().any(|m| m.ts == posted_ts(5)))
        .await;
    r.settle().await;
    let v = r.core.view();
    assert_eq!(texts(&v.messages), ["one", "two", "lost"]);
    assert!(v.messages.iter().all(|m| m.send_state == SendState::Sent));
}

#[tokio::test(start_paused = true)]
async fn unknown_conversation_syncs_once_per_few_minutes() {
    let (f, gw) = fake();
    let calls = f.calls.clone();
    let r = start(f, gw).await;
    calls.lock().unwrap().clear();
    let syncs = || {
        calls
            .lock()
            .unwrap()
            .iter()
            .filter(|c| *c == "counts")
            .count()
    };
    for ts in [C, D, E] {
        r.event(new_message("C9", msg(ts, "U1", "new dm")));
        r.settle().await;
    }
    assert_eq!(syncs(), 1);
    tokio::time::sleep(Duration::from_secs(301)).await;
    r.event(new_message("C9", msg("1700000600.000100", "U1", "later")));
    r.settle().await;
    assert_eq!(syncs(), 2);
}

#[tokio::test(start_paused = true)]
async fn own_reaction_removal_echo_counts_once() {
    let (f, gw) = fake();
    let mut a = msg(A, "U1", "one");
    // Slack lists only some of the users who reacted.
    a.reactions = vec![slack_api::Reaction {
        name: "+1".into(),
        count: 3,
        users: vec!["U1".into(), ME.into()],
    }];
    f.history.lock().unwrap().insert(
        "C1".into(),
        HistoryPage {
            messages: vec![msg(B, "U2", "two"), a],
            has_more: false,
            next_cursor: None,
        },
    );
    let r = start(f, gw).await;
    r.open("C1", 2).await;
    r.send(Command::ToggleReaction {
        channel: "C1".into(),
        ts: A.into(),
        name: "+1".into(),
    });
    r.until(|v| v.messages[0].reactions[0].count == 2).await;
    r.event(Event::ReactionRemoved {
        channel: "C1".into(),
        ts: A.into(),
        name: "+1".into(),
        user: ME.into(),
    });
    r.settle().await;
    let v = r.core.view();
    assert_eq!(v.messages[0].reactions[0].count, 2);
    assert!(!v.messages[0].reactions[0].mine);
}

#[tokio::test(start_paused = true)]
async fn older_marked_echo_keeps_read_state() {
    let (f, gw) = fake();
    let r = start(f, gw).await;
    r.event(new_message("C2", msg(D, "U1", "one")));
    r.event(new_message("C2", msg(E, "U1", "two")));
    r.until(|v| row(v, "C2").unread).await;
    let marked = |ts: &str| Event::Marked {
        channel: "C2".into(),
        ts: ts.into(),
        unread_count: None,
        mention_count: None,
    };
    r.event(marked(E));
    r.until(|v| !row(v, "C2").unread).await;
    // An older cursor arrives late.
    r.event(marked(D));
    r.settle().await;
    assert!(!row(&r.core.view(), "C2").unread);
}

#[tokio::test(start_paused = true)]
async fn mark_unread_from_another_client_moves_cursor_back() {
    let (f, gw) = fake();
    let r = start(f, gw).await;
    r.event(new_message("C2", msg(D, "U1", "one")));
    r.event(new_message("C2", msg(E, "U1", "two")));
    r.until(|v| row(v, "C2").unread).await;
    r.event(Event::Marked {
        channel: "C2".into(),
        ts: E.into(),
        unread_count: None,
        mention_count: None,
    });
    r.until(|v| !row(v, "C2").unread).await;
    // "Mark unread" on the phone: the cursor goes back, with counts.
    r.event(Event::Marked {
        channel: "C2".into(),
        ts: D.into(),
        unread_count: Some(1),
        mention_count: Some(1),
    });
    let v = r.until(|v| row(v, "C2").unread).await;
    assert_eq!(row(&v, "C2").mentions, 1);
    // A later echo of the newer cursor still marks it read again.
    r.event(Event::Marked {
        channel: "C2".into(),
        ts: E.into(),
        unread_count: Some(0),
        mention_count: Some(0),
    });
    r.until(|v| !row(v, "C2").unread).await;
}

#[tokio::test(start_paused = true)]
async fn notifications_queue_drains_once() {
    let (f, gw) = fake();
    let r = start(f, gw).await;
    assert!(r.core.take_notifications().is_empty());
    r.event(new_message("D1", msg(C, "U1", "ping")));
    // Your own message, and a channel message without a mention, notify nobody.
    r.event(new_message("D1", msg(D, ME, "pong")));
    r.event(new_message("C2", msg(D, "U1", "news")));
    r.event(new_message("C2", msg(E, "U1", "<@U0> look")));
    r.settle().await;
    let got = r.core.take_notifications();
    let titles: Vec<_> = got
        .iter()
        .map(|n| (n.title.as_str(), n.body.as_str()))
        .collect();
    assert_eq!(
        titles,
        [("Peer U1", "Peer U1: ping"), ("#news", "Peer U1: @me look")]
    );
    assert!(r.core.take_notifications().is_empty());
    // The open conversation notifies only once the window lost focus.
    r.open("D1", 1).await;
    r.event(new_message("D1", msg("1700000401.000100", "U1", "open")));
    r.settle().await;
    assert!(r.core.take_notifications().is_empty());
    r.send(Command::WindowFocus(false));
    r.event(new_message("D1", msg("1700000402.000100", "U1", "away")));
    r.settle().await;
    assert_eq!(r.core.take_notifications().len(), 1);
}

#[tokio::test(start_paused = true)]
async fn notification_carries_team_id() {
    let (f, gw) = fake();
    let r = start(f, gw).await;
    assert_eq!(r.core.view().team_id, "T1");
    r.event(new_message("D1", msg(C, "U1", "ping")));
    r.settle().await;
    let got = r.core.take_notifications();
    let teams: Vec<_> = got.iter().map(|n| n.team_id.as_str()).collect();
    assert_eq!(teams, ["T1"]);
}

#[tokio::test(start_paused = true)]
async fn first_dm_from_new_person_notifies() {
    let (f, gw) = fake();
    let r = start(f, gw).await;
    assert!(r.core.take_notifications().is_empty());
    let mut m = msg(C, "U9", "hello there");
    m.username = Some("Newbie".into());
    r.event(new_message("D9", m));
    // A channel the sidebar lacks notifies only on a mention.
    r.event(new_message("C9", msg(D, "U1", "plain")));
    r.event(new_message("C9", msg(E, "U1", "<@U0> hi")));
    r.settle().await;
    let got = r.core.take_notifications();
    let got: Vec<_> = got
        .iter()
        .map(|n| (n.title.as_str(), n.channel.as_str()))
        .collect();
    assert_eq!(got, [("Newbie", "D9"), ("#C9", "C9")]);
}

#[tokio::test(start_paused = true)]
async fn duplicate_message_notifies_once() {
    let (f, gw) = fake();
    let r = start(f, gw).await;
    r.event(new_message("D1", msg(C, "U1", "ping")));
    // The same message again, as after a reconnect.
    r.event(new_message("D1", msg(C, "U1", "ping")));
    r.event(new_message("D1", msg(D, "U1", "next")));
    r.settle().await;
    assert_eq!(r.core.take_notifications().len(), 2);
}

#[tokio::test(start_paused = true)]
async fn notify_redelivered_seen_message_no() {
    let (f, gw) = fake();
    let r = start(f, gw).await;
    r.open("D1", 1).await;
    // Seen in the focused open conversation: no notification.
    r.event(new_message("D1", msg("1700000401.000100", "U1", "open")));
    r.settle().await;
    assert!(r.core.take_notifications().is_empty());
    // Delivered again after the focus is lost (as after a reconnect): still none.
    r.send(Command::WindowFocus(false));
    r.event(new_message("D1", msg("1700000401.000100", "U1", "open")));
    r.settle().await;
    assert!(r.core.take_notifications().is_empty());
}

/// Frames the core sent since the last call.
fn frames(out: &Arc<Mutex<UnboundedReceiver<OutFrame>>>) -> Vec<OutFrame> {
    let mut rx = out.lock().unwrap();
    let mut sent = Vec::new();
    while let Ok(f) = rx.try_recv() {
        sent.push(f);
    }
    sent
}

fn sub(ids: &[&str]) -> OutFrame {
    OutFrame::PresenceSub {
        ids: ids.iter().map(|s| s.to_string()).collect(),
    }
}

fn query(ids: &[&str]) -> OutFrame {
    OutFrame::PresenceQuery {
        ids: ids.iter().map(|s| s.to_string()).collect(),
    }
}

#[tokio::test(start_paused = true)]
async fn presence_query_follows_each_sub() {
    let (f, gw) = fake();
    let out = f.out.clone();
    let boot = f.boot.clone();
    let r = start(f, gw).await;
    assert_eq!(
        frames(&out),
        [sub(&[ME, "U1"]), query(&[ME, "U1"])],
        "connect"
    );
    {
        let mut b = boot.lock().unwrap();
        b.ims.push(api_conv("D2", "", ApiKind::Im, Some("U3")));
        b.is_open.push("D2".into());
    }
    r.send(Command::Refresh);
    r.until(|v| has_row(v, "D2")).await;
    r.settle().await;
    let both = [ME, "U1", "U3"];
    assert_eq!(frames(&out), [sub(&both), query(&both)], "DM change");
}

#[tokio::test(start_paused = true)]
async fn presence_sub_sent_on_connect_with_dm_peers() {
    let (f, gw) = fake();
    let out = f.out.clone();
    let r = start(f, gw).await;
    // You and the DM peer; group DM members (U2) are not subscribed.
    assert_eq!(frames(&out), [sub(&[ME, "U1"]), query(&[ME, "U1"])]);
    // Every new connection gets it again.
    reconnect(&r).await;
    r.settle().await;
    assert_eq!(frames(&out), [sub(&[ME, "U1"]), query(&[ME, "U1"])]);
}

#[tokio::test(start_paused = true)]
async fn presence_sub_resent_when_dm_opens() {
    let (f, gw) = fake();
    let out = f.out.clone();
    let boot = f.boot.clone();
    let r = start(f, gw).await;
    frames(&out);
    // A sync with the same DMs sends nothing.
    r.send(Command::Refresh);
    r.settle().await;
    assert!(frames(&out).is_empty());
    {
        let mut b = boot.lock().unwrap();
        b.ims.push(api_conv("D2", "", ApiKind::Im, Some("U3")));
        b.is_open.push("D2".into());
    }
    r.send(Command::Refresh);
    r.until(|v| has_row(v, "D2")).await;
    r.settle().await;
    assert_eq!(
        frames(&out),
        [sub(&[ME, "U1", "U3"]), query(&[ME, "U1", "U3"])]
    );
}

#[tokio::test(start_paused = true)]
async fn presence_change_updates_dm_rows() {
    let (f, gw) = fake();
    let r = start(f, gw).await;
    assert_eq!(row(&r.core.view(), "D1").presence, None);
    r.event(Event::PresenceChange {
        users: vec!["U1".into(), "U2".into()],
        presence: Presence::Active,
    });
    let v = r
        .until(|v| row(v, "D1").presence == Some(Presence::Active))
        .await;
    // Only one-to-one DMs show a dot.
    assert_eq!(row(&v, "G1").presence, None);
    assert_eq!(row(&v, "C1").presence, None);
    let jump = |v: &ViewState| v.jump_items().into_iter().find(|j| j.id == "D1").unwrap();
    assert_eq!(jump(&v).presence, Some(Presence::Active));
    assert_eq!(v.selected_presence, None);

    r.open("D1", 1).await;
    let v = r.core.view();
    assert_eq!(v.selected_presence, Some(Presence::Active));
    r.event(Event::PresenceChange {
        users: vec!["U1".into()],
        presence: Presence::Away,
    });
    let v = r
        .until(|v| row(v, "D1").presence == Some(Presence::Away))
        .await;
    assert_eq!(v.selected_presence, Some(Presence::Away));
    assert_eq!(jump(&v).presence, Some(Presence::Away));
}

#[tokio::test(start_paused = true)]
async fn manual_presence_sets_self() {
    let (f, gw) = fake();
    let r = start(f, gw).await;
    assert_eq!(r.core.view().self_presence, None);
    r.event(Event::ManualPresenceChange {
        presence: Presence::Away,
    });
    r.until(|v| v.self_presence == Some(Presence::Away)).await;
    r.event(Event::PresenceChange {
        users: vec![ME.into()],
        presence: Presence::Active,
    });
    r.until(|v| v.self_presence == Some(Presence::Active)).await;
}

fn typing_entry(channel: &str, thread_ts: Option<&str>, name: &str) -> TypingEntry {
    TypingEntry {
        channel: channel.into(),
        thread_ts: thread_ts.map(Into::into),
        user: format!("U-{name}"),
        name: name.into(),
    }
}

#[test]
fn typing_line_formats_one_two_many() {
    let mut v = ViewState::default();
    assert_eq!(v.typing_line("C1", None), None);
    v.typing.push(typing_entry("C1", None, "Ana"));
    v.typing.push(typing_entry("C1", Some(A), "Zed"));
    v.typing.push(typing_entry("C2", None, "Kim"));
    assert_eq!(v.typing_line("C1", None).as_deref(), Some("Ana is typing…"));
    assert_eq!(
        v.typing_line("C1", Some(A)).as_deref(),
        Some("Zed is typing…")
    );
    assert_eq!(v.typing_line("C1", Some(B)), None);
    v.typing.push(typing_entry("C1", None, "Bo"));
    assert_eq!(
        v.typing_line("C1", None).as_deref(),
        Some("Ana and Bo are typing…")
    );
    v.typing.push(typing_entry("C1", None, "Cy"));
    assert_eq!(
        v.typing_line("C1", None).as_deref(),
        Some("Several people are typing…")
    );
}

fn typing(channel: &str, user: &str, thread_ts: Option<&str>) -> Event {
    Event::UserTyping {
        channel: channel.into(),
        user: user.into(),
        thread_ts: thread_ts.map(Into::into),
    }
}

#[tokio::test(start_paused = true)]
async fn typing_expires_after_6s() {
    let (f, gw) = fake();
    let r = start(f, gw).await;
    r.event(typing("C1", "U1", None));
    let v = r.until(|v| v.typing_line("C1", None).is_some()).await;
    assert_eq!(
        v.typing_line("C1", None).as_deref(),
        Some("Peer U1 is typing…")
    );
    // Another event 5 s in starts the 6 s again.
    tokio::time::sleep(Duration::from_secs(5)).await;
    r.event(typing("C1", "U1", None));
    tokio::time::sleep(Duration::from_millis(5_900)).await;
    assert!(r.core.view().typing_line("C1", None).is_some());
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(r.core.view().typing_line("C1", None), None);
    assert!(r.core.view().typing.is_empty());
}

/// A typer the cache does not know shows as "Someone" until `users.info` names them.
#[tokio::test(start_paused = true)]
async fn unknown_typer_named_after_fetch() {
    let (f, gw) = fake();
    let gate = f.user_gate.clone();
    let r = start(f, gw).await;
    hold(&gate);
    r.event(typing("C1", "U9", None));
    r.until(|v| v.typing_line("C1", None).as_deref() == Some("Someone is typing…"))
        .await;
    release(&gate);
    r.until(|v| v.typing_line("C1", None).as_deref() == Some("Peer U9 is typing…"))
        .await;
}

#[tokio::test(start_paused = true)]
async fn message_clears_typing() {
    let (f, gw) = fake();
    let r = start(f, gw).await;
    r.open("C1", 2).await;
    r.event(typing("C1", "U1", None));
    r.event(typing("C1", "U2", None));
    r.event(typing("C1", "U1", Some(A)));
    r.until(|v| v.typing_line("C1", None).as_deref() == Some("Peer U1 and Peer U2 are typing…"))
        .await;
    r.event(new_message("C1", msg(C, "U1", "three")));
    let v = r
        .until(|v| v.typing_line("C1", None).as_deref() == Some("Peer U2 is typing…"))
        .await;
    // Their typing in a thread of that channel ends too.
    assert_eq!(v.typing_line("C1", Some(A)), None);
}

#[tokio::test(start_paused = true)]
async fn own_typing_never_shown() {
    let (f, gw) = fake();
    let r = start(f, gw).await;
    r.event(typing("C1", ME, None));
    r.event(typing("C1", "U1", None));
    let v = r.until(|v| !v.typing.is_empty()).await;
    assert_eq!(v.typing.len(), 1);
    assert_eq!(
        v.typing_line("C1", None).as_deref(),
        Some("Peer U1 is typing…")
    );
}

fn typing_out(channel: &str, thread_ts: Option<&str>) -> OutFrame {
    OutFrame::Typing {
        channel: channel.into(),
        thread_ts: thread_ts.map(Into::into),
    }
}

fn typing_cmd(channel: &str, thread_ts: Option<&str>) -> Command {
    Command::Typing {
        channel: channel.into(),
        thread_ts: thread_ts.map(Into::into),
    }
}

#[tokio::test(start_paused = true)]
async fn typing_frames_throttled_per_conversation() {
    let (f, gw) = fake();
    let out = f.out.clone();
    let r = start(f, gw).await;
    frames(&out);
    r.send(typing_cmd("C1", None));
    r.send(typing_cmd("C1", None));
    r.send(typing_cmd("C1", Some(A)));
    r.send(typing_cmd("C2", None));
    // Not a conversation of this sidebar.
    r.send(typing_cmd("C9", None));
    r.settle().await;
    assert_eq!(
        frames(&out),
        [
            typing_out("C1", None),
            typing_out("C1", Some(A)),
            typing_out("C2", None)
        ]
    );
    tokio::time::sleep(Duration::from_millis(2_850)).await;
    r.send(typing_cmd("C1", None));
    r.settle().await;
    assert!(frames(&out).is_empty());
    tokio::time::sleep(Duration::from_millis(100)).await;
    r.send(typing_cmd("C1", None));
    r.settle().await;
    assert_eq!(frames(&out), [typing_out("C1", None)]);
}

/// The fake with `muted` muted at boot.
/// Boot's mute prefs with `ids` under `muted_channels`.
fn mute_list(ids: &[&str]) -> std::collections::BTreeMap<String, Vec<String>> {
    [(
        "muted_channels".to_string(),
        ids.iter().map(|s| s.to_string()).collect(),
    )]
    .into()
}

fn fake_muted(muted: &[&str]) -> (Fake, UnboundedSender<GatewayEvent>) {
    let (f, gw) = fake();
    f.boot.lock().unwrap().muted = mute_list(muted);
    (f, gw)
}

#[tokio::test(start_paused = true)]
async fn muted_channel_never_notifies() {
    let (f, gw) = fake_muted(&["C2"]);
    let r = start(f, gw).await;
    r.event(new_message("C2", msg(C, "U1", "<@U0> look")));
    r.event(new_message("C2", msg(D, "U1", "<!channel> all")));
    r.event(new_message("C1", msg(E, "U1", "<@U0> here")));
    r.settle().await;
    let got = r.core.take_notifications();
    let channels: Vec<_> = got.iter().map(|n| n.channel.as_str()).collect();
    assert_eq!(channels, ["C1"]);
}

#[tokio::test(start_paused = true)]
async fn muted_dm_never_notifies() {
    let (f, gw) = fake_muted(&["D1", "G1"]);
    let r = start(f, gw).await;
    r.send(Command::WindowFocus(false));
    r.event(new_message("D1", msg(C, "U1", "ping <@U0>")));
    r.event(new_message("G1", msg(D, "U2", "group ping")));
    r.settle().await;
    assert!(r.core.take_notifications().is_empty());
}

#[tokio::test(start_paused = true)]
async fn muted_row_not_bold_but_keeps_mentions() {
    let (f, gw) = fake_muted(&["C2"]);
    *f.counts.lock().unwrap() = counts(&[
        ("C1", true, 0, C, B),
        ("C2", true, 0, C, B),
        ("D1", false, 0, B, B),
        ("G1", false, 0, B, B),
    ]);
    let r = start(f, gw).await;
    let v = r.core.view();
    assert!(row(&v, "C1").unread && !row(&v, "C1").muted);
    let c2 = row(&v, "C2");
    assert!(c2.muted);
    assert!(!c2.unread, "a muted row is not bold for plain unreads");
    r.event(new_message("C2", msg(D, "U1", "<@U0> see this")));
    let v = r.until(|v| row(v, "C2").mentions == 1).await;
    let c2 = row(&v, "C2");
    assert!(
        c2.muted && !c2.unread,
        "the mention badge shows, the row stays dim"
    );
}

#[tokio::test(start_paused = true)]
async fn rail_badge_skips_muted_unread() {
    let (f, gw) = fake_muted(&["C2"]);
    *f.counts.lock().unwrap() = counts(&[
        ("C1", false, 0, B, B),
        ("C2", true, 0, C, B),
        ("D1", false, 0, B, B),
        ("G1", false, 0, B, B),
    ]);
    let r = start(f, gw).await;
    assert_eq!(r.core.view().rail_badge(), RailBadge::default());
    r.event(new_message("C2", msg(D, "U1", "<@U0> ping")));
    let v = r.until(|v| v.rail_badge().mentions == 1).await;
    assert!(!v.rail_badge().unread, "muted unreads leave the dot off");
    r.event(new_message("C1", msg(E, "U1", "plain")));
    let v = r.until(|v| v.rail_badge().unread).await;
    assert_eq!(v.rail_badge().mentions, 1);
}

fn pref(name: &str, value: serde_json::Value) -> Event {
    Event::PrefChange {
        name: name.into(),
        value,
    }
}

#[tokio::test(start_paused = true)]
async fn pref_change_updates_mute() {
    let (f, gw) = fake_muted(&["C2"]);
    let boot = f.boot.clone();
    let r = start(f, gw).await;
    assert!(row(&r.core.view(), "C2").muted);
    r.event(pref("muted_channels", serde_json::json!("C1, D1")));
    let v = r.until(|v| row(v, "C1").muted).await;
    assert!(row(&v, "D1").muted && !row(&v, "C2").muted);
    r.event(new_message("D1", msg(C, "U1", "quiet")));
    r.settle().await;
    assert!(r.core.take_notifications().is_empty());
    // The newer form, as a JSON string; other prefs and unreadable values change nothing.
    r.event(pref(
        "all_notifications_prefs",
        serde_json::json!(r#"{"channels":{"C2":{"muted":true},"C1":{"muted":false}}}"#),
    ));
    let v = r.until(|v| row(v, "C2").muted).await;
    assert!(
        row(&v, "C1").muted && row(&v, "D1").muted,
        "muted_channels still lists them"
    );
    r.event(pref("muted_channels", serde_json::json!(42)));
    r.event(pref(
        "all_notifications_prefs",
        serde_json::json!("{broken"),
    ));
    r.event(pref("dnd_enabled", serde_json::json!(true)));
    r.settle().await;
    assert!(row(&r.core.view(), "C2").muted);
    // A sync takes boot's list again.
    boot.lock().unwrap().muted = mute_list(&["G1"]);
    r.send(Command::Refresh);
    let v = r.until(|v| row(v, "G1").muted).await;
    assert!(!row(&v, "C2").muted);
}

#[tokio::test(start_paused = true)]
async fn im_created_triggers_sync_and_shows_dm() {
    let (f, gw) = fake();
    let boot = f.boot.clone();
    let calls = f.calls.clone();
    let r = start(f, gw).await;
    calls.lock().unwrap().clear();
    {
        let mut b = boot.lock().unwrap();
        b.ims.push(api_conv("D2", "", ApiKind::Im, Some("U3")));
        b.is_open.push("D2".into());
        let mut g2 = api_conv("G2", "mpdm-u3--u4-1", ApiKind::Mpim, None);
        g2.members = vec![ME.into(), "U3".into(), "U4".into()];
        b.mpims.push(g2);
        b.is_open.push("G2".into());
    }
    r.event(Event::ImCreated {
        channel: "D2".into(),
        user: Some("U3".into()),
    });
    let v = r.until(|v| has_row(v, "D2")).await;
    assert_eq!(row(&v, "D2").name, "Peer U3");
    assert!(calls.lock().unwrap().iter().any(|c| c == "counts"));
    r.event(Event::MpimJoined {
        channel: "G2".into(),
    });
    r.until(|v| has_row(v, "G2")).await;
    // A DM closed here and opened again shows again.
    close(&boot, "D1");
    r.event(Event::ImClose {
        channel: "D1".into(),
    });
    r.until(|v| !has_row(v, "D1")).await;
    {
        let mut b = boot.lock().unwrap();
        b.is_open.push("D1".into());
        b.ims[0].is_open = Some(true);
    }
    r.event(Event::ImCreated {
        channel: "D1".into(),
        user: Some("U1".into()),
    });
    r.until(|v| has_row(v, "D1")).await;
}

#[tokio::test(start_paused = true)]
async fn im_close_hides_dm_until_new_message() {
    let (f, gw) = fake();
    let (boot, live_counts) = (f.boot.clone(), f.counts.clone());
    let r = start(f, gw).await;
    r.event(Event::ImClose {
        channel: "D1".into(),
    });
    let v = r.until(|v| !has_row(v, "D1")).await;
    assert!(v.jump_items().iter().all(|j| j.id != "D1"));
    // Slack closes it too; a sync keeps it hidden.
    close(&boot, "D1");
    r.send(Command::Refresh);
    r.settle().await;
    assert!(!has_row(&r.core.view(), "D1"));
    // A new message makes it unread on Slack's side: the sync it starts lists it.
    *live_counts.lock().unwrap() = counts(&[
        ("C1", false, 0, B, B),
        ("C2", false, 0, B, B),
        ("D1", true, 0, C, B),
        ("G1", false, 0, B, B),
    ]);
    r.event(new_message("D1", msg(C, "U1", "back again")));
    let v = r.until(|v| has_row(v, "D1")).await;
    assert!(row(&v, "D1").unread);
}

/// Marks DM or group DM `id` closed in boot, as Slack does after `im_close`.
fn close(boot: &Mutex<UserBoot>, id: &str) {
    let mut b = boot.lock().unwrap();
    b.is_open.retain(|o| o != id);
    let b = &mut *b;
    for c in b.ims.iter_mut().chain(b.mpims.iter_mut()) {
        if c.id == id {
            c.is_open = Some(false);
        }
    }
}

/// Closed in another client, opened again there: the next sync lists it open and shows it.
#[tokio::test(start_paused = true)]
async fn sync_listing_dm_open_unhides_it() {
    let (f, gw) = fake();
    let r = start(f, gw).await;
    r.event(Event::ImClose {
        channel: "D1".into(),
    });
    r.until(|v| !has_row(v, "D1")).await;
    r.send(Command::Refresh);
    r.until(|v| has_row(v, "D1")).await;
}

#[tokio::test(start_paused = true)]
async fn im_open_unhides_dm() {
    let (f, gw) = fake();
    let (boot, calls) = (f.boot.clone(), f.calls.clone());
    let r = start(f, gw).await;
    r.event(Event::ImClose {
        channel: "D1".into(),
    });
    r.until(|v| !has_row(v, "D1")).await;
    calls.lock().unwrap().clear();
    r.event(Event::ImOpen {
        channel: "D1".into(),
        user: Some("U1".into()),
    });
    r.until(|v| has_row(v, "D1")).await;
    r.settle().await;
    assert!(calls.lock().unwrap().is_empty(), "a known DM needs no sync");
    // One the sidebar lacks comes with a sync.
    {
        let mut b = boot.lock().unwrap();
        b.ims.push(api_conv("D2", "", ApiKind::Im, Some("U3")));
        b.is_open.push("D2".into());
    }
    r.event(Event::ImOpen {
        channel: "D2".into(),
        user: Some("U3".into()),
    });
    r.until(|v| has_row(v, "D2")).await;
}

#[tokio::test(start_paused = true)]
async fn mpim_close_hides_group_dm() {
    let (f, gw) = fake();
    let boot = f.boot.clone();
    let r = start(f, gw).await;
    r.event(Event::MpimClose {
        channel: "G1".into(),
    });
    r.until(|v| !has_row(v, "G1")).await;
    close(&boot, "G1");
    r.send(Command::Refresh);
    r.settle().await;
    assert!(!has_row(&r.core.view(), "G1"));
}

#[tokio::test(start_paused = true)]
async fn im_created_during_sync_runs_another_sync() {
    let (f, gw) = fake();
    let (boot, gate) = (f.boot.clone(), f.boot_gate.clone());
    let r = start(f, gw).await;
    // A sync that read boot before the DM existed.
    hold(&gate);
    r.send(Command::Refresh);
    r.settle().await;
    {
        let mut b = boot.lock().unwrap();
        b.ims.push(api_conv("D2", "", ApiKind::Im, Some("U3")));
        b.is_open.push("D2".into());
    }
    r.event(Event::ImCreated {
        channel: "D2".into(),
        user: Some("U3".into()),
    });
    r.settle().await;
    release(&gate);
    r.until(|v| has_row(v, "D2")).await;
}

/// A DM closed while a sync waits for boot: boot, read while it was still open, does not
/// show it again.
#[tokio::test(start_paused = true)]
async fn im_close_during_sync_stays_hidden() {
    let (f, gw) = fake();
    let gate = f.boot_gate.clone();
    let r = start(f, gw).await;
    hold(&gate);
    r.send(Command::Refresh);
    r.settle().await;
    r.event(Event::ImClose {
        channel: "D1".into(),
    });
    r.until(|v| !has_row(v, "D1")).await;
    release(&gate);
    r.settle().await;
    assert!(!has_row(&r.core.view(), "D1"));
}

/// A mute changed while a sync waits for boot: boot's older list does not undo it.
#[tokio::test(start_paused = true)]
async fn pref_change_during_sync_is_kept() {
    let (f, gw) = fake();
    let gate = f.boot_gate.clone();
    let r = start(f, gw).await;
    hold(&gate);
    r.send(Command::Refresh);
    r.settle().await;
    r.event(pref("muted_channels", serde_json::json!("C1")));
    r.until(|v| row(v, "C1").muted).await;
    release(&gate);
    r.settle().await;
    assert!(row(&r.core.view(), "C1").muted);
}

#[tokio::test(start_paused = true)]
async fn pref_change_of_one_source_keeps_the_other() {
    let (f, gw) = fake();
    f.boot.lock().unwrap().muted = [
        ("muted_channels".to_string(), vec!["C1".to_string()]),
        (
            "all_notifications_prefs".to_string(),
            vec!["C2".to_string()],
        ),
    ]
    .into();
    let r = start(f, gw).await;
    let v = r.core.view();
    assert!(row(&v, "C1").muted && row(&v, "C2").muted);
    r.event(pref("muted_channels", serde_json::json!("D1")));
    let v = r.until(|v| row(v, "D1").muted).await;
    assert!(!row(&v, "C1").muted && row(&v, "C2").muted);
    r.event(pref(
        "all_notifications_prefs",
        serde_json::json!({"channels": {"C2": {"muted": false}}}),
    ));
    let v = r.until(|v| !row(v, "C2").muted).await;
    assert!(row(&v, "D1").muted);
}
