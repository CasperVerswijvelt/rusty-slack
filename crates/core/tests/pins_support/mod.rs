//! A fake Slack for the pins and bookmarks tests: one channel C1 and one DM D1 with four
//! messages each, pins and bookmarks lists the test sets, writes it can hold or refuse, and a
//! channel-fed gateway. Paused tokio time, no network.

#![allow(dead_code)]

use slack_api::{
    AuthTest, Bookmark, Conversation, ConversationCounts, ConversationKind as ConvKind, Counts,
    Event, GatewayEvent, HistoryPage, Message, PinnedItem, ScheduledMessage, Team, ThreadCounts,
    User, UserBoot,
};
use slack_core::*;
use slack_store::{Store, WorkspaceRecord};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::Notify;
use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};

pub const ME: &str = "U0";
pub const T1: &str = "1700000100.000000";
pub const T2: &str = "1700000200.000000";
pub const T3: &str = "1700000300.000000";
pub const T4: &str = "1700000400.000000";

#[derive(Default)]
pub struct Shared {
    /// The messages every conversation's history holds (their `pinned_to` as set).
    pub history: Mutex<Vec<Message>>,
    pub pins: Mutex<Vec<PinnedItem>>,
    pub pins_calls: AtomicUsize,
    /// `pins_list` waits for `list_release` while set.
    pub list_hold: AtomicBool,
    pub list_release: Notify,
    /// (pinned, ts) of each `pins.add` and `pins.remove`.
    pub pin_writes: Mutex<Vec<(bool, String)>>,
    pub pin_hold: AtomicBool,
    pub pin_release: Notify,
    pub pin_fail: AtomicBool,
    pub bookmarks: Mutex<Vec<Bookmark>>,
    pub bookmark_calls: AtomicUsize,
    /// (channel, title, link) of each `bookmarks.add`.
    pub bookmark_writes: Mutex<Vec<(String, String, String)>>,
    pub add_hold: AtomicBool,
    pub add_release: Notify,
    pub add_fail: AtomicBool,
    /// What `users.prefs.get` answers; `None` is unsupported. `prefs_calls` counts the calls.
    pub prefs: Mutex<Option<serde_json::Map<String, serde_json::Value>>>,
    pub prefs_calls: AtomicUsize,
    /// The error code `chat.shareMessage` answers with; `None` shares.
    pub share_error: Mutex<Option<&'static str>>,
    /// (channel, ts, destination, note) of each `chat.shareMessage`.
    pub shares: Mutex<Vec<(String, String, String, String)>>,
    /// `chat.postMessage` works while set; (channel, text) of each post.
    pub post_ok: AtomicBool,
    pub posts: Mutex<Vec<(String, String)>>,
    /// C1 has unread messages while set.
    pub unread: AtomicBool,
    /// What `chat.scheduledMessages.list` holds, `sched_page` per page (0: one page).
    pub scheduled: Mutex<Vec<ScheduledMessage>>,
    pub sched_page: AtomicUsize,
    /// Each scheduled call in order: `list`, `schedule <channel> <text>`, `delete <id>`.
    pub sched_log: Mutex<Vec<String>>,
    /// The thread of each `chat.scheduleMessage` call, in order.
    pub sched_threads: Mutex<Vec<Option<String>>>,
    /// The error code `chat.scheduleMessage` answers with; `None` schedules.
    pub sched_error: Mutex<Option<&'static str>>,
    pub sched_delete_fail: AtomicBool,
}

pub fn msg(ts: &str, user: &str, pinned_to: &[&str]) -> Message {
    Message {
        ts: ts.into(),
        user: Some(user.into()),
        text: format!("text {ts}"),
        pinned_to: pinned_to.iter().map(|c| c.to_string()).collect(),
        ..Default::default()
    }
}

pub fn pin(message: Message, by: &str, created: i64) -> PinnedItem {
    PinnedItem {
        created: Some(created),
        created_by: Some(by.into()),
        message,
    }
}

pub fn bookmark(id: &str, title: &str, rank: &str, parent: Option<&str>) -> Bookmark {
    Bookmark {
        id: id.into(),
        title: title.into(),
        link: Some(format!("https://example.com/{id}")),
        emoji: None,
        icon_url: None,
        kind: "link".into(),
        rank: rank.into(),
        parent_id: parent.map(Into::into),
    }
}

impl Shared {
    /// T1 and T3 by U1 (Ann), T2 and T4 by U2 (Bob); none pinned.
    pub fn plain() -> Shared {
        let s = Shared::default();
        *s.history.lock().unwrap() = vec![
            msg(T1, "U1", &[]),
            msg(T2, "U2", &[]),
            msg(T3, "U1", &[]),
            msg(T4, "U2", &[]),
        ];
        s
    }
}

struct Fake {
    s: Arc<Shared>,
    realtime: Mutex<Option<Realtime>>,
}

fn user(id: &str) -> User {
    User {
        id: id.into(),
        name: id.to_lowercase(),
        display_name: match id {
            "U1" => Some("Ann".into()),
            "U2" => Some("Bob".into()),
            _ => None,
        },
        ..Default::default()
    }
}

fn conv(id: &str, name: &str, kind: ConvKind, user: Option<&str>) -> Conversation {
    Conversation {
        id: id.into(),
        name: name.into(),
        kind,
        is_private: false,
        is_archived: false,
        is_member: true,
        is_open: Some(true),
        user: user.map(Into::into),
        members: vec![],
        latest: None,
        last_read: None,
    }
}

fn counts(id: &str, unread: bool) -> ConversationCounts {
    ConversationCounts {
        id: id.into(),
        has_unreads: unread,
        mention_count: 0,
        latest: Some(T4.into()),
        last_read: Some(if unread { T1 } else { T4 }.into()),
    }
}

fn refused() -> slack_api::Error {
    slack_api::Error::Slack {
        code: "internal_error".into(),
    }
}

impl SlackSource for Fake {
    async fn auth_test(&self) -> slack_api::Result<AuthTest> {
        Ok(AuthTest {
            user_id: ME.into(),
            team_id: "T1".into(),
            team: "Acme".into(),
            url: "https://acme.slack.com/".parse().unwrap(),
            user: None,
        })
    }
    async fn user_boot(&self) -> slack_api::Result<UserBoot> {
        Ok(UserBoot {
            self_user: user(ME),
            team: Team {
                id: "T1".into(),
                name: "Acme".into(),
                domain: None,
                url: None,
                icon: None,
            },
            channels: vec![conv("C1", "general", ConvKind::Channel, None)],
            ims: vec![conv("D1", "", ConvKind::Im, Some("U1"))],
            mpims: vec![],
            is_open: vec!["D1".into()],
            muted: Default::default(),
            channel_sort: None,
            enterprise_id: None,
        })
    }
    async fn counts(&self) -> slack_api::Result<Counts> {
        Ok(Counts {
            channels: vec![counts("C1", self.s.unread.load(Ordering::SeqCst))],
            mpims: vec![],
            ims: vec![counts("D1", false)],
            threads: ThreadCounts::default(),
        })
    }
    async fn conversation_history(
        &self,
        _: &str,
        _: u32,
        _: Option<&str>,
    ) -> slack_api::Result<HistoryPage> {
        Ok(HistoryPage {
            messages: self.s.history.lock().unwrap().clone(),
            has_more: false,
            next_cursor: None,
        })
    }
    async fn user_info(&self, id: &str) -> slack_api::Result<User> {
        Ok(user(id))
    }
    async fn history_range(
        &self,
        channel: &str,
        _: Option<&str>,
        _: Option<&str>,
        _: bool,
        _: u32,
    ) -> slack_api::Result<HistoryPage> {
        self.conversation_history(channel, 0, None).await
    }
    async fn replies(
        &self,
        _: &str,
        _: &str,
        _: u32,
        _: Option<&str>,
    ) -> slack_api::Result<HistoryPage> {
        self.conversation_history("", 0, None).await
    }
    async fn post_message(
        &self,
        channel: &str,
        text: &str,
        _: Option<&str>,
        _: bool,
    ) -> slack_api::Result<Message> {
        self.s
            .posts
            .lock()
            .unwrap()
            .push((channel.into(), text.into()));
        if !self.s.post_ok.load(Ordering::SeqCst) {
            return Err(refused());
        }
        Ok(msg("1700000900.000000", ME, &[]))
    }
    async fn users_prefs_get(
        &self,
        _: &[&str],
    ) -> slack_api::Result<serde_json::Map<String, serde_json::Value>> {
        self.s.prefs_calls.fetch_add(1, Ordering::SeqCst);
        self.s
            .prefs
            .lock()
            .unwrap()
            .clone()
            .ok_or(slack_api::Error::Unsupported)
    }
    async fn chat_share_message(
        &self,
        channel: &str,
        ts: &str,
        to: &str,
        text: &str,
    ) -> slack_api::Result<String> {
        self.s
            .shares
            .lock()
            .unwrap()
            .push((channel.into(), ts.into(), to.into(), text.into()));
        match *self.s.share_error.lock().unwrap() {
            Some(code) => Err(slack_api::Error::Slack { code: code.into() }),
            None => Ok("1700000800.000000".into()),
        }
    }
    async fn update_message(&self, _: &str, _: &str, _: &str) -> slack_api::Result<()> {
        Ok(())
    }
    async fn delete_message(&self, _: &str, _: &str) -> slack_api::Result<()> {
        Ok(())
    }
    async fn mark(&self, _: &str, _: &str) -> slack_api::Result<()> {
        Ok(())
    }
    async fn add_reaction(&self, _: &str, _: &str, _: &str) -> slack_api::Result<()> {
        Ok(())
    }
    async fn remove_reaction(&self, _: &str, _: &str, _: &str) -> slack_api::Result<()> {
        Ok(())
    }
    async fn search(&self, _: &str, _: u32) -> slack_api::Result<slack_api::SearchPage> {
        Err(slack_api::Error::Unsupported)
    }
    async fn pins_add(&self, _: &str, ts: &str) -> slack_api::Result<()> {
        self.pin_write(true, ts).await
    }
    async fn pins_remove(&self, _: &str, ts: &str) -> slack_api::Result<()> {
        self.pin_write(false, ts).await
    }
    async fn pins_list(&self, _: &str) -> slack_api::Result<Vec<PinnedItem>> {
        self.s.pins_calls.fetch_add(1, Ordering::SeqCst);
        if self.s.list_hold.load(Ordering::SeqCst) {
            self.s.list_release.notified().await;
        }
        Ok(self.s.pins.lock().unwrap().clone())
    }
    async fn bookmarks_list(&self, _: &str) -> slack_api::Result<Vec<Bookmark>> {
        self.s.bookmark_calls.fetch_add(1, Ordering::SeqCst);
        Ok(self.s.bookmarks.lock().unwrap().clone())
    }
    async fn bookmarks_add(
        &self,
        channel: &str,
        title: &str,
        link: &str,
        _: Option<&str>,
    ) -> slack_api::Result<Option<Bookmark>> {
        let n = {
            let mut writes = self.s.bookmark_writes.lock().unwrap();
            writes.push((channel.into(), title.into(), link.into()));
            writes.len()
        };
        if self.s.add_hold.load(Ordering::SeqCst) {
            self.s.add_release.notified().await;
        }
        if self.s.add_fail.load(Ordering::SeqCst) {
            return Err(refused());
        }
        let mut b = bookmark(&format!("Bk{}", 8 + n), title, "zz", None);
        b.link = Some(link.into());
        Ok(Some(b))
    }
    async fn chat_schedule_message(
        &self,
        channel: &str,
        post_at: i64,
        text: &str,
        thread_ts: Option<&str>,
    ) -> slack_api::Result<ScheduledMessage> {
        self.s
            .sched_threads
            .lock()
            .unwrap()
            .push(thread_ts.map(Into::into));
        let n = {
            let mut log = self.s.sched_log.lock().unwrap();
            log.push(format!("schedule {channel} {text}"));
            log.len()
        };
        if let Some(code) = *self.s.sched_error.lock().unwrap() {
            return Err(slack_api::Error::Slack { code: code.into() });
        }
        let item = ScheduledMessage {
            id: format!("Qnew{n}"),
            channel: channel.into(),
            post_at,
            text: text.into(),
        };
        self.s.scheduled.lock().unwrap().push(item.clone());
        Ok(item)
    }
    async fn chat_scheduled_list(
        &self,
        cursor: Option<&str>,
    ) -> slack_api::Result<(Vec<ScheduledMessage>, Option<String>)> {
        self.s.sched_log.lock().unwrap().push("list".into());
        let all = self.s.scheduled.lock().unwrap().clone();
        let size = self.s.sched_page.load(Ordering::SeqCst);
        let from: usize = cursor.and_then(|c| c.parse().ok()).unwrap_or(0);
        if size == 0 {
            return Ok((all, None));
        }
        let end = (from + size).min(all.len());
        let next = (end < all.len()).then(|| end.to_string());
        Ok((all[from..end].to_vec(), next))
    }
    async fn chat_delete_scheduled(&self, _: &str, id: &str) -> slack_api::Result<()> {
        self.s
            .sched_log
            .lock()
            .unwrap()
            .push(format!("delete {id}"));
        if self.s.sched_delete_fail.load(Ordering::SeqCst) {
            return Err(refused());
        }
        self.s.scheduled.lock().unwrap().retain(|i| i.id != id);
        Ok(())
    }
    fn realtime(&self, _: &str) -> Option<Realtime> {
        self.realtime.lock().unwrap().take()
    }
}

impl Fake {
    async fn pin_write(&self, pinned: bool, ts: &str) -> slack_api::Result<()> {
        self.s.pin_writes.lock().unwrap().push((pinned, ts.into()));
        if self.s.pin_hold.load(Ordering::SeqCst) {
            self.s.pin_release.notified().await;
        }
        if self.s.pin_fail.load(Ordering::SeqCst) {
            return Err(refused());
        }
        Ok(())
    }
}

pub struct Run {
    pub core: Core,
    pub n: Arc<Notify>,
    gw: UnboundedSender<GatewayEvent>,
    pub s: Arc<Shared>,
}

impl Run {
    pub fn send(&self, cmd: Command) {
        self.core.send(cmd);
    }

    pub fn event(&self, e: Event) {
        self.gw.send(GatewayEvent::Event(e)).unwrap();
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
        match tokio::time::timeout(Duration::from_secs(20), wait).await {
            Ok(v) => v,
            Err(_) => panic!("no matching publish; last view: {:?}", self.core.view()),
        }
    }

    /// Opens `id` and waits for its four messages and their authors' names.
    pub async fn open(&self, id: &str) -> Arc<ViewState> {
        self.send(Command::OpenChannel(id.into()));
        self.until(|v| {
            v.selected.as_deref() == Some(id)
                && v.messages.len() == 4
                && v.messages
                    .iter()
                    .all(|m| m.author != "U1" && m.author != "U2")
        })
        .await
    }

    /// Lets queued calls and publishes finish (paused time).
    pub async fn settle(&self) {
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

pub async fn start(s: Shared) -> Run {
    start_with(s, Store::open_in_memory().unwrap()).await
}

/// [`start`] on `store`, which keeps what an earlier run left.
pub async fn start_with(s: Shared, store: Store) -> Run {
    let (tx, rx) = unbounded_channel();
    let s = Arc::new(s);
    let f = Fake {
        s: s.clone(),
        realtime: Mutex::new(Some(Realtime::from_channel(rx))),
    };
    store
        .put_workspace(&WorkspaceRecord {
            team_id: "T1".into(),
            team_name: "Acme".into(),
            team_url: "https://acme.slack.com/".into(),
            self_user_id: ME.into(),
            icon_url: None,
        })
        .unwrap();
    let n = Arc::new(Notify::new());
    let notify = n.clone();
    let core = Core::start_in_runtime(
        store,
        f,
        chrono_tz::UTC,
        MediaOptions::default(),
        move || notify.notify_one(),
    );
    let run = Run { core, n, gw: tx, s };
    run.until(|v| v.status == Status::Ready).await;
    run.gw.send(GatewayEvent::Connected).unwrap();
    run.settle().await;
    run
}
