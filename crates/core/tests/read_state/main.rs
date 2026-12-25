//! Mark unread, mark all read and its undo, Refresh during a sync (#25), Cmd+J and history,
//! against a fake source and a channel-fed gateway. Paused tokio time, no network.

use slack_api::{
    AuthTest, Conversation, ConversationCounts, ConversationKind as ApiKind, Counts, Event,
    GatewayEvent, HistoryPage, Message, Team, User, UserBoot,
};
use slack_core::*;
use slack_store::{Store, WorkspaceRecord};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};
use tokio::sync::{Notify, Semaphore};
use tokio::time::Instant;

const ME: &str = "U0";
const T1: &str = "1700000100.000000";
const T2: &str = "1700000200.000000";
const T3: &str = "1700000300.000000";

/// (channel, ts, when it was called).
type MarkCall = (String, String, Instant);

#[derive(Default)]
struct Shared {
    marks: Mutex<Vec<MarkCall>>,
    /// The marks Slack took: (channel, ts).
    landed: Mutex<Vec<(String, String)>>,
    /// Channels whose marks fail.
    fail: Mutex<HashSet<String>>,
    /// Channels whose next mark fails.
    fail_once: Mutex<HashSet<String>>,
    /// When set, each mark waits for a permit before Slack answers.
    mark_gate: Mutex<Option<Arc<Semaphore>>>,
    /// Unread channels `C4`, `C5`, ... the boot lists beyond the fixed ones.
    extra: AtomicUsize,
    /// Channels whose next mark is rate limited for this long.
    limit_once: Mutex<HashMap<String, Duration>>,
    /// Marks fail with `invalid_auth`.
    dead: std::sync::atomic::AtomicBool,
    boots: AtomicUsize,
    histories: Mutex<Vec<String>>,
    /// When set, a history waits for a permit before Slack answers.
    history_gate: Mutex<Option<Arc<Semaphore>>>,
    /// Channels whose history fails, rate limited.
    history_fail: Mutex<HashSet<String>>,
    /// When set, the message every history has after the fixed ones.
    history_newest: Mutex<Option<String>>,
    /// When set, `user_boot` waits for a permit after the first boot.
    boot_gate: Mutex<Option<Arc<Semaphore>>>,
    /// The next this many boots fail, after the gate.
    boot_fail: AtomicUsize,
    /// Extra channels whose counts say read at this cursor (a stale fetch).
    counts_read: Mutex<HashMap<String, String>>,
    /// When set, `counts` takes its answer at the call, then waits for a permit to give it.
    counts_gate: Mutex<Option<Arc<Semaphore>>>,
    /// When set, what `counts` answers instead of the fixed counts.
    counts_payload: Mutex<Option<Counts>>,
}

struct Fake {
    s: Arc<Shared>,
    realtime: Mutex<Option<Realtime>>,
}

fn api_conv(id: &str, name: &str, kind: ApiKind, user: Option<&str>) -> Conversation {
    Conversation {
        id: id.into(),
        name: name.into(),
        kind,
        is_private: false,
        is_archived: false,
        is_member: true,
        is_open: Some(true),
        is_general: None,
        user: user.map(Into::into),
        members: vec![],
        latest: None,
        last_read: None,
    }
}

fn user(id: &str) -> User {
    User {
        id: id.into(),
        name: id.to_lowercase(),
        real_name: None,
        display_name: None,
        is_bot: false,
        deleted: false,
        avatar_url: None,
        ..Default::default()
    }
}

fn msg(ts: &str, user: &str) -> Message {
    Message {
        ts: ts.into(),
        user: Some(user.into()),
        text: format!("at {ts}"),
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

fn counts(id: &str, unread: bool, mentions: u32, last_read: Option<&str>) -> ConversationCounts {
    ConversationCounts {
        id: id.into(),
        has_unreads: unread,
        mention_count: mentions,
        latest: Some(T3.into()),
        last_read: last_read.map(Into::into),
    }
}

impl AppSource for Fake {}
impl slack_core::ChannelAdminSource for Fake {}
impl PeopleSource for Fake {}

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
        if self.s.boots.fetch_add(1, Ordering::SeqCst) > 0 {
            let gate = self.s.boot_gate.lock().unwrap().clone();
            if let Some(g) = gate {
                g.acquire().await.unwrap().forget();
            }
        }
        let fail = |n: usize| n.checked_sub(1);
        if self
            .s
            .boot_fail
            .try_update(Ordering::SeqCst, Ordering::SeqCst, fail)
            .is_ok()
        {
            return Err(slack_api::Error::Slack {
                code: "internal_error".into(),
            });
        }
        Ok(UserBoot {
            self_user: user(ME),
            team: Team {
                id: "T1".into(),
                name: "Acme".into(),
                domain: None,
                url: None,
                icon: None,
            },
            channels: [
                api_conv("C1", "general", ApiKind::Channel, None),
                api_conv("C2", "random", ApiKind::Channel, None),
                api_conv("C3", "design", ApiKind::Channel, None),
            ]
            .into_iter()
            .chain(
                self.extra()
                    .map(|id| api_conv(&id, &id, ApiKind::Channel, None)),
            )
            .collect(),
            ims: vec![api_conv("D1", "", ApiKind::Im, Some("U1"))],
            mpims: vec![],
            is_open: vec!["D1".into()],
            muted: Default::default(),
            channel_sort: None,
            sidebar_behavior: None,
            enterprise_id: None,
            notify_prefs: Default::default(),
        })
    }
    async fn counts(&self) -> slack_api::Result<Counts> {
        let counts = self.counts_now();
        let gate = self.s.counts_gate.lock().unwrap().clone();
        if let Some(g) = gate {
            g.acquire().await.unwrap().forget();
        }
        Ok(counts)
    }
    async fn conversation_history(
        &self,
        id: &str,
        _: u32,
        _: Option<&str>,
    ) -> slack_api::Result<HistoryPage> {
        self.s.histories.lock().unwrap().push(id.into());
        let gate = self.s.history_gate.lock().unwrap().clone();
        if let Some(g) = gate {
            g.acquire().await.unwrap().forget();
        }
        if self.s.history_fail.lock().unwrap().contains(id) {
            return Err(slack_api::Error::RateLimited {
                retry_after: Duration::from_secs(30),
            });
        }
        Ok(HistoryPage {
            // Newest first, as Slack returns them.
            messages: (self.s.history_newest.lock().unwrap().iter())
                .map(String::as_str)
                .chain([T3, T2, T1])
                .map(|ts| msg(ts, "U1"))
                .collect(),
            has_more: false,
            next_cursor: None,
        })
    }
    async fn user_info(&self, id: &str) -> slack_api::Result<User> {
        Ok(user(id))
    }
    async fn history_range(
        &self,
        _: &str,
        _: Option<&str>,
        _: Option<&str>,
        _: bool,
        _: u32,
    ) -> slack_api::Result<HistoryPage> {
        Ok(HistoryPage {
            messages: vec![],
            has_more: false,
            next_cursor: None,
        })
    }
    async fn replies(
        &self,
        _: &str,
        _: &str,
        _: u32,
        _: Option<&str>,
    ) -> slack_api::Result<HistoryPage> {
        Ok(HistoryPage {
            messages: vec![],
            has_more: false,
            next_cursor: None,
        })
    }
    async fn post_message(
        &self,
        _: &str,
        _: &str,
        _: Option<&str>,
        _: bool,
    ) -> slack_api::Result<Message> {
        Err(slack_api::Error::Slack { code: "no".into() })
    }
    async fn update_message(&self, _: &str, _: &str, _: &str) -> slack_api::Result<()> {
        Ok(())
    }
    async fn delete_message(&self, _: &str, _: &str) -> slack_api::Result<()> {
        Ok(())
    }
    async fn mark(&self, channel: &str, ts: &str) -> slack_api::Result<()> {
        self.s
            .marks
            .lock()
            .unwrap()
            .push((channel.into(), ts.into(), Instant::now()));
        let gate = self.s.mark_gate.lock().unwrap().clone();
        if let Some(g) = gate {
            g.acquire().await.unwrap().forget();
        }
        if let Some(wait) = self.s.limit_once.lock().unwrap().remove(channel) {
            return Err(slack_api::Error::RateLimited { retry_after: wait });
        }
        if self.s.dead.load(Ordering::SeqCst) {
            return Err(slack_api::Error::InvalidAuth);
        }
        if self.s.fail.lock().unwrap().contains(channel)
            || self.s.fail_once.lock().unwrap().remove(channel)
        {
            return Err(slack_api::Error::Slack {
                code: "internal_error".into(),
            });
        }
        self.s
            .landed
            .lock()
            .unwrap()
            .push((channel.into(), ts.into()));
        Ok(())
    }
    async fn add_reaction(&self, _: &str, _: &str, _: &str) -> slack_api::Result<()> {
        Ok(())
    }
    async fn remove_reaction(&self, _: &str, _: &str, _: &str) -> slack_api::Result<()> {
        Ok(())
    }
    async fn search(&self, _: &str, _: u32) -> slack_api::Result<slack_api::SearchPage> {
        Err(slack_api::Error::Slack {
            code: "not_used".into(),
        })
    }
    fn realtime(&self, _: &str) -> Option<Realtime> {
        self.realtime.lock().unwrap().take()
    }
}

impl Fake {
    /// The counts Slack has now: the payload when set, else the fixed ones.
    fn counts_now(&self) -> Counts {
        if let Some(c) = self.s.counts_payload.lock().unwrap().clone() {
            return c;
        }
        Counts {
            channels: [
                counts("C1", true, 0, Some(T1)),
                counts("C2", true, 2, None),
                counts("C3", false, 0, Some(T3)),
            ]
            .into_iter()
            .chain(
                self.extra()
                    .map(|id| match self.s.counts_read.lock().unwrap().get(&id) {
                        Some(ts) => counts(&id, false, 0, Some(ts)),
                        None => counts(&id, true, 0, Some(T1)),
                    }),
            )
            .collect(),
            mpims: vec![],
            ims: vec![counts("D1", true, 1, Some(T2))],
            threads: Default::default(),
        }
    }

    fn extra(&self) -> impl Iterator<Item = String> {
        (4..4 + self.s.extra.load(Ordering::SeqCst)).map(|n| format!("C{n}"))
    }
}

fn store() -> Store {
    with_workspace(Store::open_in_memory().unwrap())
}

fn with_workspace(store: Store) -> Store {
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
    s: Arc<Shared>,
}

impl Run {
    fn send(&self, cmd: Command) {
        self.core.send(cmd);
    }

    fn marks(&self) -> Vec<(String, String)> {
        let marks = self.s.marks.lock().unwrap();
        marks
            .iter()
            .map(|(c, t, _)| (c.clone(), t.clone()))
            .collect()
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
        match tokio::time::timeout(Duration::from_secs(20), wait).await {
            Ok(v) => v,
            Err(_) => panic!("no matching publish; last view: {:?}", self.core.view()),
        }
    }

    async fn settle(&self) {
        tokio::time::sleep(Duration::from_millis(50)).await;
    }

    async fn open(&self, id: &str) -> Arc<ViewState> {
        self.send(Command::OpenChannel(id.into()));
        self.until(|v| v.selected.as_deref() == Some(id) && v.messages.len() == 3)
            .await
    }
}

async fn start() -> Run {
    start_with(0).await
}

/// Starts with `extra` more unread channels.
async fn start_with(extra: usize) -> Run {
    start_on(store(), extra).await
}

async fn start_on(store: Store, extra: usize) -> Run {
    let (tx, rx) = unbounded_channel();
    let s = Arc::new(Shared::default());
    s.extra.store(extra, Ordering::SeqCst);
    let f = Fake {
        s: s.clone(),
        realtime: Mutex::new(Some(Realtime::from_channel(rx))),
    };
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

fn row<'a>(v: &'a ViewState, id: &str) -> &'a ChannelRow {
    v.sections
        .iter()
        .flat_map(|s| &s.rows)
        .find(|r| r.id == id)
        .unwrap()
}

fn divider(v: &ViewState) -> Option<String> {
    first_unread_ts(v)
}

fn unread_ids(v: &ViewState) -> Vec<String> {
    v.sections
        .iter()
        .flat_map(|s| &s.rows)
        .filter(|r| r.unread || r.mentions > 0)
        .map(|r| r.id.clone())
        .collect()
}

/// The cursors Slack took for `channel`, in order.
fn landed(r: &Run, channel: &str) -> Vec<String> {
    let landed = r.s.landed.lock().unwrap().clone();
    landed
        .into_iter()
        .filter(|m| m.0 == channel)
        .map(|m| m.1)
        .collect()
}

fn echo(r: &Run, channel: &str, ts: &str, unread: u32) {
    r.gw.send(GatewayEvent::Event(Event::Marked {
        channel: channel.into(),
        ts: ts.into(),
        unread_count: Some(unread),
        mention_count: None,
    }))
    .unwrap();
}

/// Opens C1 again and marks it read here.
async fn read_c1_again(r: &Run) {
    r.open("C3").await;
    r.open("C1").await;
    r.send(Command::MarkRead {
        channel: "C1".into(),
    });
    r.until(|v| !row(v, "C1").unread).await;
    tokio::time::sleep(Duration::from_secs(2)).await;
}

/// The marks sent for `channel`, in order.
fn sent(r: &Run, channel: &str) -> Vec<String> {
    r.marks()
        .into_iter()
        .filter(|m| m.0 == channel)
        .map(|m| m.1)
        .collect()
}

fn mention(ts: &str) -> Message {
    Message {
        text: format!("<@{ME}> at {ts}"),
        ..msg(ts, "U1")
    }
}

/// A cache file whose conversation writes fail while `fail` is set, through a trigger
/// added by a second connection. Its folder goes on drop.
struct FailingStore(std::path::PathBuf);

impl FailingStore {
    fn new(name: &str) -> (FailingStore, Store) {
        let dir =
            std::env::temp_dir().join(format!("rusty-slack-test-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let store = with_workspace(Store::open(&dir.join("cache.sqlite")).unwrap());
        (FailingStore(dir), store)
    }

    fn fail(&self, on: bool) {
        let conn = rusqlite::Connection::open(self.0.join("cache.sqlite")).unwrap();
        let sql = if on {
            "CREATE TRIGGER fail_convs BEFORE INSERT ON conversations \
             BEGIN SELECT RAISE(ABORT, 'test'); END"
        } else {
            "DROP TRIGGER fail_convs"
        };
        conn.execute_batch(sql).unwrap();
    }
}

impl Drop for FailingStore {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Mark all read, then a full sync in which another device read C40 to `t4` fails on its
/// store write.
async fn mark_all_then_failed_sync(name: &str, t4: &str) -> (Run, FailingStore) {
    let (fs, store) = FailingStore::new(name);
    let r = start_on(store, 80).await;
    r.send(Command::MarkAllRead);
    r.until(|v| unread_ids(v).is_empty()).await;
    r.settle().await;
    r.s.counts_read
        .lock()
        .unwrap()
        .insert("C40".into(), t4.into());
    fs.fail(true);
    let boots = r.s.boots.load(Ordering::SeqCst);
    r.send(Command::Refresh);
    r.until(|v| matches!(v.status, Status::Error(_))).await;
    assert_eq!(r.s.boots.load(Ordering::SeqCst), boots + 1);
    (r, fs)
}

/// Opens C1 and holds `counts` from now on; each call takes its answer when it starts.
async fn hold_counts(r: &Run) -> Arc<Semaphore> {
    r.open("C1").await;
    let gate = Arc::new(Semaphore::new(0));
    *r.s.counts_gate.lock().unwrap() = Some(gate.clone());
    gate
}

/// Marks C1 read and lets Slack take it.
async fn mark_c1_read(r: &Run) {
    r.send(Command::MarkRead {
        channel: "C1".into(),
    });
    r.until(|v| !row(v, "C1").unread).await;
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert_eq!(landed(r, "C1"), [T3]);
}

mod failed_store;
mod mark_all;
mod mark_unread;
mod on_view;
mod races_and_undo;
mod sends;
