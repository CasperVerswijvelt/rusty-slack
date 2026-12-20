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
        Ok(HistoryPage {
            // Newest first, as Slack returns them.
            messages: [T3, T2, T1].iter().map(|ts| msg(ts, "U1")).collect(),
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

#[test]
fn ts_before_handles_carry() {
    assert_eq!(ts_before("1700000000.000100"), "1700000000.000099");
    assert_eq!(ts_before("1700000000.000000"), "1699999999.999999");
    assert_eq!(ts_before("1700000000.5"), "1700000000.499999");
    assert_eq!(ts_before("1700000000"), "1699999999.999999");
}

#[tokio::test(start_paused = true)]
async fn mark_unread_sets_cursor_before_message() {
    let r = start().await;
    r.open("C1").await;
    r.send(Command::MarkRead {
        channel: "C1".into(),
    });
    r.until(|v| !row(v, "C1").unread).await;
    r.send(Command::MarkUnread {
        channel: "C1".into(),
        ts: T2.into(),
    });
    r.until(|v| row(v, "C1").unread).await;
    // The second mark waits out the spacing after the first.
    tokio::time::sleep(Duration::from_secs(2)).await;
    let before = "1700000199.999999";
    assert_eq!(
        r.marks(),
        [("C1".into(), T3.into()), ("C1".into(), before.into())]
    );
    assert_eq!(landed(&r, "C1").last().map(String::as_str), Some(before));
    // Our own echo of the backwards mark: shown as it is, unread.
    echo(&r, "C1", before, 2);
    r.settle().await;
    assert!(row(&r.core.view(), "C1").unread);
}

#[tokio::test(start_paused = true)]
async fn first_unread_is_divider_ts() {
    let r = start().await;
    // C1's cursor is at T1: the divider sits on T2.
    let v = r.open("C1").await;
    assert_eq!(first_unread_ts(&v).as_deref(), Some(T2));
    // C3 is read: no divider.
    let v = r.open("C3").await;
    assert_eq!(first_unread_ts(&v), None);
}

#[tokio::test(start_paused = true)]
async fn mark_unread_moves_divider() {
    let r = start().await;
    let v = r.open("C1").await;
    assert_eq!(divider(&v).as_deref(), Some(T2));
    r.send(Command::MarkUnread {
        channel: "C1".into(),
        ts: T3.into(),
    });
    let v = r.until(|v| divider(v).as_deref() == Some(T3)).await;
    assert!(row(&v, "C1").unread);
    r.send(Command::MarkUnread {
        channel: "C1".into(),
        ts: T1.into(),
    });
    r.until(|v| divider(v).as_deref() == Some(T1)).await;
}

#[tokio::test(start_paused = true)]
async fn mark_unread_survives_viewed_latest_until_reopen() {
    let r = start().await;
    r.open("C1").await;
    r.send(Command::MarkUnread {
        channel: "C1".into(),
        ts: T3.into(),
    });
    r.until(|v| row(v, "C1").unread).await;
    r.settle().await;
    let sent = r.marks().len();
    // Seeing the newest message does not mark it read again.
    r.send(Command::ViewedLatest {
        channel: "C1".into(),
    });
    tokio::time::sleep(Duration::from_secs(3)).await;
    assert!(row(&r.core.view(), "C1").unread);
    assert_eq!(r.marks().len(), sent);
    // Esc still marks it read.
    r.send(Command::MarkRead {
        channel: "C1".into(),
    });
    r.until(|v| !row(v, "C1").unread).await;
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert_eq!(landed(&r, "C1").last().map(String::as_str), Some(T3));
    // Unread again, then opened again: seeing the newest message marks it.
    r.send(Command::MarkUnread {
        channel: "C1".into(),
        ts: T3.into(),
    });
    r.until(|v| row(v, "C1").unread).await;
    r.open("C3").await;
    r.open("C1").await;
    r.send(Command::ViewedLatest {
        channel: "C1".into(),
    });
    r.until(|v| !row(v, "C1").unread).await;
}

#[tokio::test(start_paused = true)]
async fn mark_failure_toasts_drops_wish_and_shows_next_server_value() {
    let r = start().await;
    r.open("C1").await;
    r.send(Command::MarkRead {
        channel: "C1".into(),
    });
    r.until(|v| !row(v, "C1").unread).await;
    tokio::time::sleep(Duration::from_secs(2)).await;
    r.s.fail.lock().unwrap().insert("C1".into());
    r.send(Command::MarkUnread {
        channel: "C1".into(),
        ts: T3.into(),
    });
    let v = r.until(|v| v.toast.is_some()).await;
    assert_eq!(v.toast.as_ref().unwrap().text, "Could not mark as unread.");
    assert_eq!(v.status, Status::Ready);
    assert_eq!(landed(&r, "C1"), [T3]);
    // No wish is left: the next server value shows.
    echo(&r, "C1", T3, 0);
    r.until(|v| !row(v, "C1").unread).await;
    tokio::time::sleep(Duration::from_secs(5)).await;
    assert_eq!(landed(&r, "C1"), [T3]);
}

#[tokio::test(start_paused = true)]
async fn invalid_auth_on_mark_signs_out() {
    let r = start().await;
    r.open("C1").await;
    r.s.dead.store(true, Ordering::SeqCst);
    r.send(Command::MarkRead {
        channel: "C1".into(),
    });
    r.until(|v| v.status == Status::SignedOut { by_user: false })
        .await;
    assert!(landed(&r, "C1").is_empty());
}

fn unread_ids(v: &ViewState) -> Vec<String> {
    v.sections
        .iter()
        .flat_map(|s| &s.rows)
        .filter(|r| r.unread || r.mentions > 0)
        .map(|r| r.id.clone())
        .collect()
}

#[tokio::test(start_paused = true)]
async fn mark_all_read_is_optimistic_and_spaces_calls() {
    let r = start().await;
    assert_eq!(unread_ids(&r.core.view()), ["C1", "C2", "D1"]);
    let t0 = Instant::now();
    r.send(Command::MarkAllRead);
    let v = r.until(|v| unread_ids(v).is_empty()).await;
    let toast = v.toast.clone().unwrap();
    assert_eq!(toast.text, "Marked all as read");
    assert_eq!(toast.undo, Some(Command::UndoMarkAllRead));
    // Optimistic: shown read before Slack heard of more than one.
    assert!(r.marks().len() <= 1);
    tokio::time::sleep(Duration::from_secs(5)).await;
    let marks = r.s.marks.lock().unwrap().clone();
    let ids: Vec<&str> = marks.iter().map(|m| m.0.as_str()).collect();
    assert_eq!(ids, ["C1", "C2", "D1"]);
    assert!(marks.iter().all(|m| m.1 == T3));
    assert!(marks[0].2 - t0 < Duration::from_millis(100));
    assert_eq!(marks[1].2 - marks[0].2, Duration::from_millis(1200));
    assert_eq!(marks[2].2 - marks[1].2, Duration::from_millis(1200));
    for id in ["C1", "C2", "D1"] {
        assert_eq!(landed(&r, id), [T3], "{id}");
    }
    assert!(unread_ids(&r.core.view()).is_empty());
}

#[tokio::test(start_paused = true)]
async fn mark_all_read_failure_toasts_and_retries_rate_limit() {
    let r = start().await;
    r.s.fail.lock().unwrap().insert("C2".into());
    r.s.limit_once
        .lock()
        .unwrap()
        .insert("D1".into(), Duration::from_secs(3));
    r.send(Command::MarkAllRead);
    r.until(|v| unread_ids(v).is_empty()).await;
    let v = r
        .until(|v| v.toast.as_ref().is_some_and(|t| t.undo.is_none()))
        .await;
    assert_eq!(v.toast.as_ref().unwrap().text, "Could not mark as read.");
    tokio::time::sleep(Duration::from_secs(10)).await;
    // D1 was rate limited once: tried again after its Retry-After, then read.
    let marks = r.s.marks.lock().unwrap().clone();
    let d1: Vec<Instant> = marks.iter().filter(|m| m.0 == "D1").map(|m| m.2).collect();
    assert_eq!(d1.len(), 2);
    assert_eq!(d1[1] - d1[0], Duration::from_secs(3));
    assert_eq!(landed(&r, "C1"), [T3]);
    assert!(landed(&r, "C2").is_empty());
    assert_eq!(landed(&r, "D1"), [T3]);
}

#[tokio::test(start_paused = true)]
async fn undo_mark_all_read_restores_cursors() {
    let r = start().await;
    r.send(Command::MarkAllRead);
    r.until(|v| unread_ids(v).is_empty()).await;
    // C1 and C2 are sent (0 s, 1.2 s); D1 still waits (2.4 s).
    tokio::time::sleep(Duration::from_millis(1500)).await;
    r.send(Command::UndoMarkAllRead);
    let v = r.until(|v| unread_ids(v) == ["C1", "C2", "D1"]).await;
    assert_eq!(row(&v, "C2").mentions, 2);
    assert_eq!(row(&v, "D1").mentions, 1);
    assert_eq!(v.toast, None);
    tokio::time::sleep(Duration::from_secs(10)).await;
    // C1 and D1 go back to their old cursors; C2 had none (local only).
    assert_eq!(landed(&r, "C1"), [T3, T1]);
    assert_eq!(landed(&r, "C2"), [T3]);
    assert_eq!(landed(&r, "D1").last().map(String::as_str), Some(T2));
    assert_eq!(unread_ids(&r.core.view()), ["C1", "C2", "D1"]);
}

#[tokio::test(start_paused = true)]
async fn second_mark_all_after_window_undo_restores_only_new_batch() {
    let r = start().await;
    r.send(Command::MarkAllRead);
    r.until(|v| unread_ids(v).is_empty()).await;
    // Every mark is sent and the undo window is over.
    tokio::time::sleep(Duration::from_secs(15)).await;
    let t4 = "1700000400.000000";
    r.gw.send(GatewayEvent::Event(Event::Message {
        channel: "C3".into(),
        message: msg(t4, "U1"),
    }))
    .unwrap();
    r.until(|v| unread_ids(v) == ["C3"]).await;
    let sent = r.marks().len();
    r.send(Command::MarkAllRead);
    r.until(|v| unread_ids(v).is_empty()).await;
    r.settle().await;
    r.send(Command::UndoMarkAllRead);
    let v = r.until(|v| unread_ids(v) == ["C3"]).await;
    tokio::time::sleep(Duration::from_secs(5)).await;
    assert_eq!(unread_ids(&r.core.view()), ["C3"]);
    assert_eq!(unread_ids(&v), ["C3"]);
    // Only C3 is marked, then marked back; the first batch stays read on Slack.
    assert_eq!(
        r.marks()[sent..],
        [("C3".into(), t4.into()), ("C3".into(), T3.into())]
    );
}

#[tokio::test(start_paused = true)]
async fn mark_unread_during_mark_all_drain_stays_unread() {
    let r = start().await;
    r.send(Command::MarkAllRead);
    r.until(|v| unread_ids(v).is_empty()).await;
    // C1 is sent at once; D1 waits its turn (2.4 s).
    r.send(Command::MarkUnread {
        channel: "D1".into(),
        ts: T3.into(),
    });
    r.until(|v| row(v, "D1").unread).await;
    tokio::time::sleep(Duration::from_secs(5)).await;
    assert!(row(&r.core.view(), "D1").unread);
    assert_eq!(landed(&r, "D1"), [ts_before(T3)]);
    let d1: Vec<String> = r
        .marks()
        .into_iter()
        .filter(|m| m.0 == "D1")
        .map(|m| m.1)
        .collect();
    assert_eq!(d1, [ts_before(T3)]);
}

#[tokio::test(start_paused = true)]
async fn new_mark_all_cancels_undo_remarks() {
    let r = start().await;
    r.send(Command::MarkAllRead);
    r.until(|v| unread_ids(v).is_empty()).await;
    tokio::time::sleep(Duration::from_secs(3)).await;
    let sent = r.marks().len();
    // Marks C1 back to T1 now, D1 back to T2 1.2 s later.
    r.send(Command::UndoMarkAllRead);
    r.until(|v| unread_ids(v) == ["C1", "C2", "D1"]).await;
    r.settle().await;
    r.send(Command::MarkAllRead);
    r.until(|v| unread_ids(v).is_empty()).await;
    tokio::time::sleep(Duration::from_secs(5)).await;
    let after = r.marks()[sent..].to_vec();
    assert!(
        !after.contains(&("D1".into(), T2.into())),
        "the undo's marks back stop: {after:?}"
    );
    // The new batch's cursors are the last word on Slack.
    for id in ["C1", "C2", "D1"] {
        assert_eq!(landed(&r, id).last().map(String::as_str), Some(T3), "{id}");
    }
    assert!(unread_ids(&r.core.view()).is_empty());
}

#[tokio::test(start_paused = true)]
async fn refresh_during_sync_runs_again_with_refetch() {
    let r = start().await;
    r.open("C1").await;
    r.settle().await;
    let gate = Arc::new(Semaphore::new(0));
    *r.s.boot_gate.lock().unwrap() = Some(gate.clone());
    let boots = r.s.boots.load(Ordering::SeqCst);
    let fetched = r.s.histories.lock().unwrap().len();
    r.send(Command::Refresh);
    r.settle().await;
    // The first refresh waits in `user_boot`; a second one is asked for meanwhile.
    assert_eq!(r.s.boots.load(Ordering::SeqCst), boots + 1);
    r.send(Command::Refresh);
    r.settle().await;
    gate.add_permits(10);
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert_eq!(r.s.boots.load(Ordering::SeqCst), boots + 2);
    // Each run refetched the open conversation.
    let histories = r.s.histories.lock().unwrap()[fetched..].to_vec();
    assert_eq!(histories, ["C1", "C1"]);
}

#[tokio::test(start_paused = true)]
async fn back_does_not_push() {
    let r = start().await;
    r.open("C1").await;
    r.open("C2").await;
    r.open("C3").await;
    assert!(r.core.view().can_back);
    r.send(Command::Back);
    let v = r.until(|v| v.selected.as_deref() == Some("C2")).await;
    assert!(v.can_back && v.can_forward);
    r.send(Command::Back);
    let v = r.until(|v| v.selected.as_deref() == Some("C1")).await;
    assert!(!v.can_back && v.can_forward);
    r.send(Command::Forward);
    r.until(|v| v.selected.as_deref() == Some("C2")).await;
    r.send(Command::Forward);
    let v = r.until(|v| v.selected.as_deref() == Some("C3")).await;
    assert!(v.can_back && !v.can_forward);
}

#[tokio::test(start_paused = true)]
async fn mark_unread_during_in_flight_mark_all_stays_unread() {
    let r = start().await;
    // The mark all read's first mark waits 30 s for its retry.
    r.s.limit_once
        .lock()
        .unwrap()
        .insert("C1".into(), Duration::from_secs(30));
    r.send(Command::MarkAllRead);
    r.until(|v| unread_ids(v).is_empty()).await;
    r.settle().await;
    r.send(Command::MarkUnread {
        channel: "C1".into(),
        ts: T3.into(),
    });
    r.until(|v| row(v, "C1").unread).await;
    tokio::time::sleep(Duration::from_secs(40)).await;
    assert!(row(&r.core.view(), "C1").unread);
    let c1: Vec<String> = r
        .marks()
        .into_iter()
        .filter(|m| m.0 == "C1")
        .map(|m| m.1)
        .collect();
    // Slack's last word on C1 is the unread cursor.
    assert_eq!(c1.last(), Some(&ts_before(T3)), "{c1:?}");
    assert_eq!(landed(&r, "C1"), [ts_before(T3)]);
}

#[tokio::test(start_paused = true)]
async fn new_mark_all_cancels_rate_limited_undo_remark() {
    let r = start().await;
    r.send(Command::MarkAllRead);
    r.until(|v| unread_ids(v).is_empty()).await;
    // Every mark is sent and the drain is idle.
    tokio::time::sleep(Duration::from_secs(5)).await;
    // The undo's first mark back (C1) waits 30 s.
    r.s.limit_once
        .lock()
        .unwrap()
        .insert("C1".into(), Duration::from_secs(30));
    r.send(Command::UndoMarkAllRead);
    r.until(|v| unread_ids(v) == ["C1", "C2", "D1"]).await;
    r.settle().await;
    r.send(Command::MarkAllRead);
    r.until(|v| unread_ids(v).is_empty()).await;
    tokio::time::sleep(Duration::from_secs(40)).await;
    // Slack still holds T3, the new batch's cursor: the undo's retry of T1 is not sent.
    let tried = r
        .marks()
        .into_iter()
        .filter(|m| *m == ("C1".into(), T1.into()));
    assert_eq!(tried.count(), 1);
    let c1 = landed(&r, "C1");
    assert_eq!(c1.last().map(String::as_str), Some(T3), "{c1:?}");
    assert!(unread_ids(&r.core.view()).is_empty());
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

#[tokio::test(start_paused = true)]
async fn undo_after_mark_unread_keeps_unread_cursor() {
    let r = start().await;
    // C1's mark all read mark waits 30 s for its retry.
    r.s.limit_once
        .lock()
        .unwrap()
        .insert("C1".into(), Duration::from_secs(30));
    r.send(Command::MarkAllRead);
    r.until(|v| unread_ids(v).is_empty()).await;
    r.settle().await;
    r.send(Command::MarkUnread {
        channel: "C1".into(),
        ts: T2.into(),
    });
    r.until(|v| row(v, "C1").unread).await;
    r.settle().await;
    r.send(Command::UndoMarkAllRead);
    r.until(|v| unread_ids(v) == ["C1", "C2", "D1"]).await;
    tokio::time::sleep(Duration::from_secs(40)).await;
    assert!(row(&r.core.view(), "C1").unread);
    let c1 = landed(&r, "C1");
    // The user's mark unread came after the mark all read: Slack keeps it.
    assert_eq!(c1.last(), Some(&ts_before(T2)), "{c1:?}");
}

#[tokio::test(start_paused = true)]
async fn late_mark_all_echo_does_not_override_mark_unread() {
    let r = start().await;
    r.s.limit_once
        .lock()
        .unwrap()
        .insert("C1".into(), Duration::from_secs(30));
    r.send(Command::MarkAllRead);
    r.until(|v| unread_ids(v).is_empty()).await;
    r.settle().await;
    r.send(Command::MarkUnread {
        channel: "C1".into(),
        ts: T3.into(),
    });
    r.until(|v| row(v, "C1").unread).await;
    tokio::time::sleep(Duration::from_secs(40)).await;
    // The echoes of what was sent, in order: the mark all read's, then the unread one.
    echo(&r, "C1", T3, 0);
    echo(&r, "C1", &ts_before(T3), 1);
    r.settle().await;
    assert!(row(&r.core.view(), "C1").unread);
    assert_eq!(landed(&r, "C1").last(), Some(&ts_before(T3)));
}

#[tokio::test(start_paused = true)]
async fn rate_limited_unread_resend_does_not_undo_a_later_read() {
    let r = start().await;
    r.open("C1").await;
    r.send(Command::MarkRead {
        channel: "C1".into(),
    });
    r.until(|v| !row(v, "C1").unread).await;
    r.settle().await;
    // The mark unread waits 30 s for its retry.
    r.s.limit_once
        .lock()
        .unwrap()
        .insert("C1".into(), Duration::from_secs(30));
    r.send(Command::MarkUnread {
        channel: "C1".into(),
        ts: T3.into(),
    });
    r.until(|v| row(v, "C1").unread).await;
    r.settle().await;
    // Opened again and seen: read.
    r.open("C3").await;
    r.open("C1").await;
    r.send(Command::ViewedLatest {
        channel: "C1".into(),
    });
    r.until(|v| !row(v, "C1").unread).await;
    tokio::time::sleep(Duration::from_secs(40)).await;
    // The retry sent the read wish: the unread cursor never landed.
    assert_eq!(landed(&r, "C1"), [T3, T3]);
    assert!(!row(&r.core.view(), "C1").unread);
    // Slack's echo of the read keeps it read.
    echo(&r, "C1", T3, 0);
    r.settle().await;
    assert!(!row(&r.core.view(), "C1").unread);
}

#[tokio::test(start_paused = true)]
async fn second_undo_keeps_rate_limited_remark() {
    let r = start().await;
    r.send(Command::MarkAllRead);
    r.until(|v| unread_ids(v).is_empty()).await;
    // C1 is sent at once; C2 and D1 still wait.
    r.settle().await;
    r.s.limit_once
        .lock()
        .unwrap()
        .insert("C1".into(), Duration::from_secs(30));
    // Marks C1 back to T1: rate limited.
    r.send(Command::UndoMarkAllRead);
    r.until(|v| unread_ids(v) == ["C1", "C2", "D1"]).await;
    r.settle().await;
    // Queued behind the running drain's spacing, then undone before it is sent.
    r.send(Command::MarkAllRead);
    r.until(|v| unread_ids(v).is_empty()).await;
    r.settle().await;
    r.send(Command::UndoMarkAllRead);
    r.until(|v| unread_ids(v) == ["C1", "C2", "D1"]).await;
    tokio::time::sleep(Duration::from_secs(40)).await;
    assert!(row(&r.core.view(), "C1").unread);
    let c1 = landed(&r, "C1");
    assert_eq!(c1.last().map(String::as_str), Some(T1), "{c1:?}");
    assert_eq!(landed(&r, "D1").last().map(String::as_str), Some(T2));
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

#[tokio::test(start_paused = true)]
async fn read_after_other_device_unread_is_sent() {
    let r = start().await;
    r.open("C1").await;
    r.send(Command::MarkRead {
        channel: "C1".into(),
    });
    r.until(|v| !row(v, "C1").unread).await;
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert_eq!(landed(&r, "C1"), [T3]);
    // Another device marks it unread.
    echo(&r, "C1", &ts_before(T3), 1);
    r.until(|v| row(v, "C1").unread).await;
    read_c1_again(&r).await;
    assert_eq!(landed(&r, "C1"), [T3, T3]);
}

#[tokio::test(start_paused = true)]
async fn read_after_reconnect_unread_is_sent() {
    let r = start().await;
    r.open("C1").await;
    r.send(Command::MarkRead {
        channel: "C1".into(),
    });
    r.until(|v| !row(v, "C1").unread).await;
    r.settle().await;
    // Offline meanwhile another device marked it unread: the reconnect's counts say T1.
    r.gw.send(GatewayEvent::Connected).unwrap();
    r.until(|v| row(v, "C1").unread).await;
    r.settle().await;
    read_c1_again(&r).await;
    assert_eq!(landed(&r, "C1"), [T3, T3]);
}

#[tokio::test(start_paused = true)]
async fn other_device_read_at_earlier_sent_ts_applies() {
    let r = start().await;
    r.open("C1").await;
    r.send(Command::MarkRead {
        channel: "C1".into(),
    });
    r.until(|v| !row(v, "C1").unread).await;
    r.settle().await;
    // Our own echo of T3.
    echo(&r, "C1", T3, 0);
    r.settle().await;
    // Another device marks it unread, then read at T3 again.
    echo(&r, "C1", &ts_before(T3), 1);
    r.until(|v| row(v, "C1").unread).await;
    echo(&r, "C1", T3, 0);
    r.until(|v| !row(v, "C1").unread).await;
    tokio::time::sleep(Duration::from_secs(5)).await;
    assert_eq!(landed(&r, "C1"), [T3]);
}

#[tokio::test(start_paused = true)]
async fn counts_and_full_sync_during_pending_send_are_never_sent_back() {
    let r = start().await;
    r.open("C1").await;
    r.send(Command::MarkRead {
        channel: "C1".into(),
    });
    r.until(|v| !row(v, "C1").unread).await;
    tokio::time::sleep(Duration::from_secs(2)).await;
    // The mark unread waits 30 s for its retry.
    r.s.limit_once
        .lock()
        .unwrap()
        .insert("C1".into(), Duration::from_secs(30));
    r.send(Command::MarkUnread {
        channel: "C1".into(),
        ts: T3.into(),
    });
    r.until(|v| row(v, "C1").unread).await;
    r.settle().await;
    // A reconnect's counts and a full sync both say T1 meanwhile.
    r.gw.send(GatewayEvent::Connected).unwrap();
    r.settle().await;
    r.send(Command::Refresh);
    tokio::time::sleep(Duration::from_secs(40)).await;
    let wish = ts_before(T3);
    assert_eq!(landed(&r, "C1"), [T3.to_string(), wish.clone()]);
    assert!(!r.marks().contains(&("C1".into(), T1.into())));
    assert!(row(&r.core.view(), "C1").unread);
    assert_eq!(divider(&r.core.view()).as_deref(), Some(T3));
    // Settled: the next counts show as they are, and are not sent.
    let sent = r.marks().len();
    r.gw.send(GatewayEvent::Connected).unwrap();
    tokio::time::sleep(Duration::from_secs(5)).await;
    assert_eq!(r.marks().len(), sent);
}

#[tokio::test(start_paused = true)]
async fn failed_send_keeps_newer_wish() {
    let r = start().await;
    let gate = Arc::new(Semaphore::new(0));
    *r.s.mark_gate.lock().unwrap() = Some(gate.clone());
    r.s.fail_once.lock().unwrap().insert("C1".into());
    r.send(Command::MarkAllRead);
    r.until(|v| unread_ids(v).is_empty()).await;
    r.settle().await;
    // C1's T3 is in flight; the user marks C1 unread meanwhile; then T3 fails.
    r.send(Command::MarkUnread {
        channel: "C1".into(),
        ts: T3.into(),
    });
    r.until(|v| row(v, "C1").unread).await;
    gate.add_permits(100);
    tokio::time::sleep(Duration::from_secs(10)).await;
    assert_eq!(landed(&r, "C1"), [ts_before(T3)]);
    assert!(row(&r.core.view(), "C1").unread);
}

#[tokio::test(start_paused = true)]
async fn single_read_is_not_queued_behind_mark_all() {
    let r = start_with(80).await;
    r.send(Command::MarkAllRead);
    r.until(|v| unread_ids(v).is_empty()).await;
    r.settle().await;
    let t4 = "1700000400.000000";
    r.gw.send(GatewayEvent::Event(Event::Message {
        channel: "C3".into(),
        message: msg(t4, "U1"),
    }))
    .unwrap();
    r.until(|v| unread_ids(v) == ["C3"]).await;
    r.send(Command::MarkRead {
        channel: "C3".into(),
    });
    r.until(|v| unread_ids(v).is_empty()).await;
    tokio::time::sleep(Duration::from_millis(1500)).await;
    assert_eq!(landed(&r, "C3"), [t4]);
    // The batch is far from done.
    assert!(r.marks().len() < 10, "{}", r.marks().len());
}

#[tokio::test(start_paused = true)]
async fn queued_mark_all_does_not_move_back_past_other_device_read() {
    let r = start_with(80).await;
    r.send(Command::MarkAllRead);
    r.until(|v| unread_ids(v).is_empty()).await;
    r.settle().await;
    // C40 waits in the batch; a newer message comes and another device reads it.
    let t4 = "1700000400.000000";
    r.gw.send(GatewayEvent::Event(Event::Message {
        channel: "C40".into(),
        message: msg(t4, "U1"),
    }))
    .unwrap();
    r.settle().await;
    // The echo raises the wish past the press-time cursor (T3): without it, T3 goes out.
    echo(&r, "C40", t4, 0);
    r.settle().await;
    assert!(!row(&r.core.view(), "C40").unread);
    tokio::time::sleep(Duration::from_secs(150)).await;
    let c40: Vec<String> = r
        .marks()
        .into_iter()
        .filter(|m| m.0 == "C40")
        .map(|m| m.1)
        .collect();
    assert_eq!(c40, [t4]);
    assert_eq!(landed(&r, "C83"), [T3]);
}

#[tokio::test(start_paused = true)]
async fn rate_limited_changed_wish_waits() {
    let r = start().await;
    let gate = Arc::new(Semaphore::new(0));
    *r.s.mark_gate.lock().unwrap() = Some(gate.clone());
    r.s.limit_once
        .lock()
        .unwrap()
        .insert("C1".into(), Duration::from_secs(30));
    r.send(Command::MarkAllRead);
    r.until(|v| unread_ids(v).is_empty()).await;
    r.settle().await;
    // Another device reads C1 further while the first mark is in the call, then Slack limits it.
    let t4 = "1700000400.000000";
    echo(&r, "C1", t4, 0);
    r.settle().await;
    gate.add_permits(100);
    tokio::time::sleep(Duration::from_secs(60)).await;
    let marks = r.s.marks.lock().unwrap().clone();
    let c1: Vec<Instant> = marks.iter().filter(|m| m.0 == "C1").map(|m| m.2).collect();
    assert_eq!(c1.len(), 2, "{marks:?}");
    assert!(c1[1] - c1[0] >= Duration::from_secs(30));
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

#[tokio::test(start_paused = true)]
async fn message_after_mark_all_stays_unread() {
    let r = start_with(80).await;
    r.send(Command::MarkAllRead);
    r.until(|v| unread_ids(v).is_empty()).await;
    r.settle().await;
    // C40 waits in the batch; a mention comes after the press.
    let t4 = "1700000400.000000";
    r.gw.send(GatewayEvent::Event(Event::Message {
        channel: "C40".into(),
        message: mention(t4),
    }))
    .unwrap();
    let v = r.until(|v| row(v, "C40").unread).await;
    assert_eq!(row(&v, "C40").mentions, 1);
    tokio::time::sleep(Duration::from_secs(150)).await;
    // Slack ends at the press-time cursor: the mention stays unread.
    assert_eq!(sent(&r, "C40"), [T3]);
    assert_eq!(landed(&r, "C40"), [T3]);
    echo(&r, "C40", T3, 1);
    r.settle().await;
    let v = r.core.view();
    assert!(row(&v, "C40").unread);
    assert_eq!(row(&v, "C40").mentions, 1);
}

#[tokio::test(start_paused = true)]
async fn busy_channel_does_not_block_drain() {
    let r = start().await;
    let gate = Arc::new(Semaphore::new(0));
    *r.s.mark_gate.lock().unwrap() = Some(gate.clone());
    r.send(Command::MarkAllRead);
    r.until(|v| unread_ids(v).is_empty()).await;
    r.settle().await;
    // C1's mark is in flight; messages keep coming in C1 during each call.
    for i in 0..5 {
        r.gw.send(GatewayEvent::Event(Event::Message {
            channel: "C1".into(),
            message: msg(&format!("17000004{i:02}.000000"), "U1"),
        }))
        .unwrap();
        r.settle().await;
        gate.add_permits(1);
        r.settle().await;
    }
    gate.add_permits(100);
    tokio::time::sleep(Duration::from_secs(10)).await;
    assert_eq!(sent(&r, "C1"), [T3]);
    assert_eq!(landed(&r, "C2"), [T3]);
    assert_eq!(landed(&r, "D1"), [T3]);
}

#[tokio::test(start_paused = true)]
async fn undo_restores_channel_already_marked() {
    let r = start().await;
    r.send(Command::MarkAllRead);
    r.until(|v| unread_ids(v).is_empty()).await;
    r.settle().await;
    // A message comes in D1 before its turn (2.4 s); then it is sent and Slack echoes it.
    let t4 = "1700000400.000000";
    r.gw.send(GatewayEvent::Event(Event::Message {
        channel: "D1".into(),
        message: msg(t4, "U1"),
    }))
    .unwrap();
    tokio::time::sleep(Duration::from_millis(2600)).await;
    let took = landed(&r, "D1");
    assert_eq!(took.len(), 1);
    echo(&r, "D1", &took[0], u32::from(took[0] != t4));
    r.settle().await;
    r.send(Command::UndoMarkAllRead);
    r.until(|v| unread_ids(v) == ["C1", "C2", "D1"]).await;
    tokio::time::sleep(Duration::from_secs(10)).await;
    assert_eq!(landed(&r, "D1").last().map(String::as_str), Some(T2));
}

#[tokio::test(start_paused = true)]
async fn stale_sync_does_not_cancel_mark_all() {
    let r = start_with(80).await;
    r.open("C40").await;
    r.send(Command::MarkRead {
        channel: "C40".into(),
    });
    r.until(|v| !row(v, "C40").unread).await;
    r.settle().await;
    r.send(Command::MarkUnread {
        channel: "C40".into(),
        ts: T3.into(),
    });
    r.until(|v| row(v, "C40").unread).await;
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert_eq!(landed(&r, "C40"), [T3.to_string(), ts_before(T3)]);
    r.open("C1").await;
    // Counts fetched before the mark unread landed still say read at T3.
    r.s.counts_read
        .lock()
        .unwrap()
        .insert("C40".into(), T3.into());
    r.send(Command::MarkAllRead);
    r.until(|v| unread_ids(v).is_empty()).await;
    r.settle().await;
    // C40 still waits in the batch when the stale counts apply.
    r.gw.send(GatewayEvent::Connected).unwrap();
    r.settle().await;
    r.send(Command::Refresh);
    tokio::time::sleep(Duration::from_secs(150)).await;
    assert_eq!(landed(&r, "C40").last().map(String::as_str), Some(T3));
    assert!(!row(&r.core.view(), "C40").unread);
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

#[tokio::test(start_paused = true)]
async fn failed_store_write_still_raises_mark_all_wish_and_row() {
    let t4 = "1700000400.000000";
    let (r, _fs) = mark_all_then_failed_sync("failed-write-raise", t4).await;
    // The failed sync raised row and wish together: Undo leaves C40 at the other device's
    // read, and its queued mark goes out at that newer read.
    r.send(Command::UndoMarkAllRead);
    r.until(|v| unread_ids(v).contains(&"C1".to_string())).await;
    tokio::time::sleep(Duration::from_secs(150)).await;
    assert!(!row(&r.core.view(), "C40").unread);
    assert_eq!(sent(&r, "C40"), [t4]);
}

#[tokio::test(start_paused = true)]
async fn failed_store_write_keeps_mark_all_row_and_wish_in_step() {
    let t4 = "1700000400.000000";
    // The next good sync agrees with the raise: Undo still leaves C40 alone.
    let (r, fs) = mark_all_then_failed_sync("failed-write-next", t4).await;
    fs.fail(false);
    r.send(Command::Refresh);
    r.until(|v| v.status == Status::Ready).await;
    r.settle().await;
    r.send(Command::UndoMarkAllRead);
    r.until(|v| unread_ids(v).contains(&"C1".to_string())).await;
    tokio::time::sleep(Duration::from_secs(150)).await;
    assert!(!row(&r.core.view(), "C40").unread);
    assert_eq!(sent(&r, "C40"), [t4]);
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

#[tokio::test(start_paused = true)]
async fn counts_fetched_before_a_mark_settles_do_not_unread_the_row() {
    let r = start().await;
    let gate = hold_counts(&r).await;
    // A reconnect's counts are fetched while C1 is still unread at T1.
    r.gw.send(GatewayEvent::Connected).unwrap();
    r.settle().await;
    mark_c1_read(&r).await;
    gate.add_permits(10);
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert!(!row(&r.core.view(), "C1").unread);
    assert_eq!(sent(&r, "C1"), [T3]);
}

#[tokio::test(start_paused = true)]
async fn full_sync_fetched_before_a_mark_settles_does_not_unread_the_row() {
    let r = start().await;
    r.open("C1").await;
    let gate = Arc::new(Semaphore::new(0));
    *r.s.boot_gate.lock().unwrap() = Some(gate.clone());
    // A full sync fetches while C1 is still unread at T1.
    r.send(Command::Refresh);
    r.settle().await;
    mark_c1_read(&r).await;
    gate.add_permits(10);
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert_eq!(r.core.view().status, Status::Ready);
    assert!(!row(&r.core.view(), "C1").unread);
    assert_eq!(sent(&r, "C1"), [T3]);
}

#[tokio::test(start_paused = true)]
async fn counts_fetched_after_a_mark_still_apply() {
    let r = start().await;
    let gate = hold_counts(&r).await;
    mark_c1_read(&r).await;
    // Then another device read C1 to t4, and a mention came at t5.
    let (t4, t5) = ("1700000400.000000", "1700000500.000000");
    *r.s.counts_payload.lock().unwrap() = Some(Counts {
        channels: vec![ConversationCounts {
            latest: Some(t5.into()),
            ..counts("C1", true, 1, Some(t4))
        }],
        mpims: vec![],
        ims: vec![],
        threads: Default::default(),
    });
    r.gw.send(GatewayEvent::Connected).unwrap();
    r.settle().await;
    gate.add_permits(10);
    tokio::time::sleep(Duration::from_secs(2)).await;
    let v = r.core.view();
    assert!(row(&v, "C1").unread);
    assert_eq!(row(&v, "C1").mentions, 1);
    assert_eq!(sent(&r, "C1"), [T3]);
}

#[tokio::test(start_paused = true)]
async fn refresh_during_failed_sync_runs_again() {
    let r = start().await;
    let gate = Arc::new(Semaphore::new(0));
    *r.s.boot_gate.lock().unwrap() = Some(gate.clone());
    r.s.boot_fail.store(1, Ordering::SeqCst);
    let boots = r.s.boots.load(Ordering::SeqCst);
    r.send(Command::Refresh);
    r.settle().await;
    assert_eq!(r.s.boots.load(Ordering::SeqCst), boots + 1);
    // Asked for while the first one waits in `user_boot`, which then fails.
    r.send(Command::Refresh);
    r.settle().await;
    gate.add_permits(10);
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert_eq!(r.s.boots.load(Ordering::SeqCst), boots + 2);
    assert_eq!(r.core.view().status, Status::Ready);
}

#[tokio::test(start_paused = true)]
async fn failing_sync_without_refresh_does_not_retry() {
    let r = start().await;
    r.s.boot_fail.store(1, Ordering::SeqCst);
    let boots = r.s.boots.load(Ordering::SeqCst);
    r.send(Command::Refresh);
    r.until(|v| matches!(v.status, Status::Error(_))).await;
    tokio::time::sleep(Duration::from_secs(5)).await;
    assert_eq!(r.s.boots.load(Ordering::SeqCst), boots + 1);
    assert!(matches!(r.core.view().status, Status::Error(_)));
}

#[tokio::test(start_paused = true)]
async fn retry_after_failed_sync_refetches_open_conversation() {
    let r = start().await;
    r.open("C1").await;
    r.settle().await;
    let gate = Arc::new(Semaphore::new(0));
    *r.s.boot_gate.lock().unwrap() = Some(gate.clone());
    r.s.boot_fail.store(1, Ordering::SeqCst);
    let fetched = r.s.histories.lock().unwrap().len();
    r.send(Command::Refresh);
    r.settle().await;
    // A new conversation asks for a sync without a refetch while the Refresh waits.
    r.gw.send(GatewayEvent::Event(Event::MpimJoined {
        channel: "G9".into(),
    }))
    .unwrap();
    r.settle().await;
    gate.add_permits(10);
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert_eq!(r.core.view().status, Status::Ready);
    // The retry run does the failed Refresh's refetch.
    assert_eq!(r.s.histories.lock().unwrap()[fetched..], ["C1"]);
}
