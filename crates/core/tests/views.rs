//! Views (Unreads, Threads, DMs), the top group items and how a shown view hides the open
//! conversation, against a fake source and a channel-fed gateway. Paused tokio time, no network.

use slack_api::{
    AuthTest, Conversation, ConversationCounts, ConversationKind as ApiKind, Counts, Event,
    GatewayEvent, HistoryPage, Message, Team, ThreadCounts, ThreadSummary, ThreadsView, User,
    UserBoot,
};
use slack_core::*;
use slack_store::{MessageRecord, Store, WorkspaceRecord};
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::Notify;
use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};

const ME: &str = "U0";
const T1: &str = "1700000100.000000";
const T2: &str = "1700000200.000000";
const T3: &str = "1700000300.000000";
const T4: &str = "1700000400.000000";
const T5: &str = "1700000500.000000";
const T6: &str = "1700000600.000000";
const R1: &str = "1700000010.000000";
const R2: &str = "1700000020.000000";
const R3: &str = "1700000030.000000";
const R4: &str = "1700000040.000000";

#[derive(Default)]
struct Shared {
    /// Extra unread channels `X0..Xn`, after the base ones.
    extra: usize,
    /// Messages `history_range` answers per call.
    range_count: usize,
    /// `threads.has_unreads` in counts.
    threads_unread: AtomicBool,
    marks: Mutex<Vec<(String, String)>>,
    /// (channel, oldest, limit) of `history_range` calls.
    ranges: Mutex<Vec<(String, Option<String>, u32)>>,
    in_flight: AtomicUsize,
    max_in_flight: AtomicUsize,
    /// (channel, limit) of `conversation_history` calls.
    histories: Mutex<Vec<(String, u32)>>,
    /// `current_ts` of `threads_view` calls.
    thread_pages: Mutex<Vec<Option<String>>>,
    /// (channel, thread_ts, ts, read) of `thread_mark` calls.
    thread_marks: Mutex<Vec<(String, String, String, bool)>>,
    /// Threads marked read: their next `getView` shows no unread reply.
    read_threads: Mutex<HashSet<String>>,
    /// `conversations.mark` fails.
    fail_marks: AtomicBool,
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
        members: if kind == ApiKind::Mpim {
            vec![ME.into(), "U1".into(), "U2".into()]
        } else {
            vec![]
        },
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
        ..Default::default()
    }
}

fn counts(id: &str, unread: bool, mentions: u32, latest: &str) -> ConversationCounts {
    ConversationCounts {
        id: id.into(),
        has_unreads: unread,
        mention_count: mentions,
        latest: Some(latest.into()),
        last_read: Some(T1.into()),
    }
}

/// A followed thread in C1 rooted at `root`, with 3 replies up to `latest`.
fn thread(root: &str, latest: &str, unread: bool) -> ThreadSummary {
    let mut r = msg(root, "U1", &format!("root {root}"));
    r.thread_ts = Some(root.into());
    r.reply_count = 3;
    r.latest_reply = Some(latest.into());
    let reply = |ts: &str| {
        let mut m = msg(ts, "U2", &format!("reply {ts}"));
        m.thread_ts = Some(root.into());
        m
    };
    let replies = vec![reply(T1), reply(T2), reply(latest)];
    ThreadSummary {
        channel: "C1".into(),
        root: r,
        last_read: Some(if unread { root.into() } else { latest.into() }),
        subscribed: true,
        latest_replies: replies.clone(),
        unread_replies: if unread {
            replies[1..].to_vec()
        } else {
            vec![]
        },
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
        let mut channels = vec![
            api_conv("C1", "general", ApiKind::Channel, None),
            api_conv("C2", "random", ApiKind::Channel, None),
            api_conv("C3", "design", ApiKind::Channel, None),
        ];
        for i in 0..self.s.extra {
            channels.push(api_conv(
                &format!("X{i:02}"),
                &format!("x{i:02}"),
                ApiKind::Channel,
                None,
            ));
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
            channels,
            ims: vec![
                api_conv("D1", "", ApiKind::Im, Some("U1")),
                api_conv("D2", "", ApiKind::Im, Some("U2")),
            ],
            mpims: vec![api_conv("G1", "mpdm-u1--u2-1", ApiKind::Mpim, None)],
            is_open: vec!["D1".into(), "D2".into(), "G1".into()],
            muted: Default::default(),
            channel_sort: None,
            enterprise_id: None,
            notify_prefs: Default::default(),
        })
    }
    async fn counts(&self) -> slack_api::Result<Counts> {
        let mut channels = vec![
            counts("C1", true, 0, T3),
            counts("C2", true, 2, T3),
            counts("C3", false, 0, T1),
        ];
        for i in 0..self.s.extra {
            channels.push(counts(&format!("X{i:02}"), true, 0, T3));
        }
        Ok(Counts {
            channels,
            mpims: vec![counts("G1", false, 0, T1)],
            ims: vec![counts("D1", true, 1, T2), counts("D2", false, 0, T3)],
            threads: ThreadCounts {
                has_unreads: self.s.threads_unread.load(Ordering::SeqCst),
                mention_count: 1,
            },
        })
    }
    async fn conversation_history(
        &self,
        id: &str,
        limit: u32,
        _: Option<&str>,
    ) -> slack_api::Result<HistoryPage> {
        self.s.histories.lock().unwrap().push((id.into(), limit));
        let all = [T3, T2, T1].map(|ts| msg(ts, "U1", &format!("hello <@U1> *{id}* {ts}")));
        Ok(HistoryPage {
            messages: all.into_iter().take(limit as usize).collect(),
            has_more: limit < 3,
            next_cursor: None,
        })
    }
    async fn user_info(&self, id: &str) -> slack_api::Result<User> {
        Ok(user(id))
    }
    async fn history_range(
        &self,
        channel: &str,
        oldest: Option<&str>,
        _: Option<&str>,
        _: bool,
        limit: u32,
    ) -> slack_api::Result<HistoryPage> {
        self.s
            .ranges
            .lock()
            .unwrap()
            .push((channel.into(), oldest.map(Into::into), limit));
        let now = self.s.in_flight.fetch_add(1, Ordering::SeqCst) + 1;
        self.s.max_in_flight.fetch_max(now, Ordering::SeqCst);
        tokio::time::sleep(Duration::from_millis(10)).await;
        self.s.in_flight.fetch_sub(1, Ordering::SeqCst);
        // Newest first, after T1; authored by a user the cache does not know.
        let n = self.s.range_count.max(2);
        let messages = (0..n)
            .rev()
            .map(|i| {
                let ts = format!("17000002{i:02}.000000");
                msg(&ts, "U9", &format!("unread {i}"))
            })
            .collect();
        Ok(HistoryPage {
            messages,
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
            .push((channel.into(), ts.into()));
        if self.s.fail_marks.load(Ordering::SeqCst) {
            return Err(slack_api::Error::Slack { code: "no".into() });
        }
        Ok(())
    }
    async fn leave(&self, _: &str) -> slack_api::Result<()> {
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
    async fn threads_view(
        &self,
        current_ts: Option<&str>,
        _limit: u32,
    ) -> slack_api::Result<ThreadsView> {
        self.s
            .thread_pages
            .lock()
            .unwrap()
            .push(current_ts.map(Into::into));
        let read = self.s.read_threads.lock().unwrap().clone();
        let t = |root: &str, latest: &str, unread: bool| {
            thread(root, latest, unread && !read.contains(root))
        };
        // Slack's order: newest latest reply first.
        let (threads, has_more) = match current_ts {
            None => (
                vec![t(R3, T6, true), t(R1, T5, false), t(R2, T4, true)],
                true,
            ),
            Some(_) => (vec![t(R4, T3, false)], false),
        };
        Ok(ThreadsView {
            threads,
            has_more,
            max_ts: Some(T6.into()),
            total_unread_replies: 4,
            new_threads_count: 0,
        })
    }
    async fn thread_mark(
        &self,
        channel: &str,
        thread_ts: &str,
        ts: &str,
        read: bool,
    ) -> slack_api::Result<()> {
        self.s.thread_marks.lock().unwrap().push((
            channel.into(),
            thread_ts.into(),
            ts.into(),
            read,
        ));
        self.s.read_threads.lock().unwrap().insert(thread_ts.into());
        Ok(())
    }
    fn realtime(&self, _: &str) -> Option<Realtime> {
        self.realtime.lock().unwrap().take()
    }
}

fn store_at(path: Option<&PathBuf>) -> Store {
    let store = match path {
        Some(p) => Store::open(p).unwrap(),
        None => Store::open_in_memory().unwrap(),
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

    async fn until(&self, pred: impl Fn(&ViewState) -> bool) -> Arc<ViewState> {
        until(&self.core, &self.n, pred).await
    }

    async fn settle(&self) {
        tokio::time::sleep(Duration::from_millis(50)).await;
    }

    async fn open(&self, id: &str) -> Arc<ViewState> {
        self.send(Command::OpenChannel(id.into()));
        self.until(|v| {
            v.selected.as_deref() == Some(id) && v.messages.len() == 3 && v.view.is_none()
        })
        .await
    }

    async fn show(&self, kind: ViewKind) -> Arc<ViewState> {
        self.send(Command::OpenView(kind));
        self.until(|v| shown(v) == Some(kind)).await
    }

    /// Shows side list `kind` (D21): the pane shows the conversation.
    async fn show_side(&self, kind: ViewKind) -> Arc<ViewState> {
        self.send(Command::OpenView(kind));
        self.until(|v| side(v) == Some(kind) && v.view.is_none())
            .await
    }
}

async fn until(core: &Core, n: &Notify, pred: impl Fn(&ViewState) -> bool) -> Arc<ViewState> {
    let wait = async {
        loop {
            let v = core.view();
            if pred(&v) {
                return v;
            }
            n.notified().await;
        }
    };
    match tokio::time::timeout(Duration::from_secs(20), wait).await {
        Ok(v) => v,
        Err(_) => panic!("no matching publish; last view: {:?}", core.view()),
    }
}

fn shown(v: &ViewState) -> Option<ViewKind> {
    v.view.as_ref().map(|d| d.kind)
}

fn side(v: &ViewState) -> Option<ViewKind> {
    v.side.as_ref().map(|d| d.kind)
}

async fn start_with(s: Shared, store: Store) -> Run {
    let (tx, rx) = unbounded_channel();
    let s = Arc::new(s);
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

async fn start() -> Run {
    start_with(Shared::default(), store_at(None)).await
}

fn row<'a>(v: &'a ViewState, id: &str) -> &'a ChannelRow {
    v.sections
        .iter()
        .flat_map(|s| &s.rows)
        .find(|r| r.id == id)
        .unwrap()
}

fn groups(v: &ViewState) -> &[UnreadGroup] {
    v.view.as_ref().map_or(&[], |d| d.unreads())
}

fn loaded(v: &ViewState) -> bool {
    let g = groups(v);
    !g.is_empty() && g.iter().all(|g| g.state == ViewStatus::Ready)
}

fn threads(v: &ViewState) -> Vec<(String, u32)> {
    v.view
        .as_ref()
        .and_then(|d| d.threads())
        .map(|t| {
            t.items
                .iter()
                .map(|i| (i.thread_ts.clone(), i.unread))
                .collect()
        })
        .unwrap_or_default()
}

#[tokio::test(start_paused = true)]
async fn open_view_and_home_restores_conversation() {
    let r = start().await;
    r.open("C1").await;
    r.send(Command::Search {
        query: "x".into(),
        page: 1,
    });
    r.until(|v| v.search.is_some()).await;
    let v = r.show_side(ViewKind::Dms).await;
    assert!(v.search.is_none(), "a view closes the search");
    assert_eq!(v.selected.as_deref(), Some("C1"));
    // A view the source cannot load shows its error.
    r.show_side(ViewKind::Later).await;
    r.until(|v| {
        v.side
            .as_ref()
            .is_some_and(|d| matches!(d.state, ViewStatus::Error(_)))
    })
    .await;
    r.send(Command::OpenView(ViewKind::Home));
    let v = r.until(|v| v.view.is_none() && v.side.is_none()).await;
    assert_eq!(v.selected.as_deref(), Some("C1"));
    assert_eq!(v.messages.len(), 3);
}

#[tokio::test(start_paused = true)]
async fn view_rebuilt_only_on_input_change() {
    let r = start().await;
    let v = r.show(ViewKind::Unreads).await;
    drop(v);
    let v = r.until(loaded).await;
    let before = v.view.clone().unwrap();
    r.gw.send(GatewayEvent::Event(Event::UserTyping {
        channel: "C1".into(),
        user: "U1".into(),
        thread_ts: None,
    }))
    .unwrap();
    let v = r.until(|v| !v.typing.is_empty()).await;
    assert!(Arc::ptr_eq(&before, v.view.as_ref().unwrap()));
    r.gw.send(GatewayEvent::Event(Event::PresenceChange {
        users: vec!["U1".into()],
        presence: Presence::Away,
    }))
    .unwrap();
    r.settle().await;
    assert!(Arc::ptr_eq(&before, r.core.view().view.as_ref().unwrap()));
    // An input change builds it again.
    r.send(Command::MarkGroupRead {
        channel: "C1".into(),
    });
    let v = r.until(|v| groups(v).len() == 2).await;
    assert!(!Arc::ptr_eq(&before, v.view.as_ref().unwrap()));
}

#[tokio::test(start_paused = true)]
async fn view_open_suppresses_auto_mark() {
    let r = start().await;
    r.open("D1").await;
    r.show(ViewKind::Threads).await;
    r.send(Command::WindowFocus(true));
    r.send(Command::ViewedLatest {
        channel: "D1".into(),
    });
    tokio::time::sleep(Duration::from_secs(3)).await;
    assert!(r.s.marks.lock().unwrap().is_empty());
    assert!(row(&r.core.view(), "D1").unread);
    // The hidden conversation is not open: its new message notifies and stays unread.
    r.gw.send(GatewayEvent::Event(Event::Message {
        channel: "D1".into(),
        message: msg(T6, "U1", "are you there"),
    }))
    .unwrap();
    r.settle().await;
    assert_eq!(r.core.take_notifications().len(), 1);
    assert!(row(&r.core.view(), "D1").unread);
}

#[tokio::test(start_paused = true)]
async fn view_switch_records_history() {
    let r = start().await;
    r.open("C1").await;
    r.show(ViewKind::Unreads).await;
    r.show(ViewKind::Threads).await;
    r.send(Command::Back);
    let v = r
        .until(|v| shown(v) == Some(ViewKind::Unreads) && v.can_forward)
        .await;
    assert!(v.can_back);
    r.send(Command::Back);
    let v = r.until(|v| v.view.is_none()).await;
    assert_eq!(v.selected.as_deref(), Some("C1"));
    assert!(!v.can_back);
    r.send(Command::Forward);
    r.until(|v| shown(v) == Some(ViewKind::Unreads)).await;
    // The sidebar order starts with the top group.
    let order = r.core.view().sidebar_order();
    assert_eq!(
        order[..3],
        [
            NavTarget::View(ViewKind::Unreads),
            NavTarget::View(ViewKind::Threads),
            NavTarget::View(ViewKind::Later)
        ]
    );
}

#[tokio::test(start_paused = true)]
async fn top_items_bold_from_counts() {
    let s = Shared::default();
    s.threads_unread.store(true, Ordering::SeqCst);
    let r = start_with(s, store_at(None)).await;
    let v = r.core.view();
    let items: Vec<(ViewKind, bool)> = v.top_items.iter().map(|t| (t.kind, t.bold)).collect();
    assert_eq!(
        items,
        [
            (ViewKind::Unreads, true),
            (ViewKind::Threads, true),
            (ViewKind::Later, false)
        ]
    );
    assert_eq!(v.top_items[1].count, 1);
    // A reconnect's counts say no thread is unread.
    r.s.threads_unread.store(false, Ordering::SeqCst);
    r.gw.send(GatewayEvent::Connected).unwrap();
    r.until(|v| !v.top_items[1].bold).await;
}

#[tokio::test(start_paused = true)]
async fn unreads_groups_mentions_first() {
    let r = start().await;
    r.show(ViewKind::Unreads).await;
    let v = r.until(loaded).await;
    let ids: Vec<&str> = groups(&v).iter().map(|g| g.channel.as_str()).collect();
    // Mentions first (#random, then the DM), then the rest in sidebar order.
    assert_eq!(ids, ["C2", "D1", "C1"]);
    let g = &groups(&v)[0];
    assert_eq!(g.title, "#random");
    assert_eq!(g.mentions, 2);
    // Messages after the read cursor; their unknown author is fetched.
    assert_eq!(g.rows.len(), 2);
    assert_eq!(g.rows[0].author, "u9");
    let ranges = r.s.ranges.lock().unwrap().clone();
    assert!(ranges.contains(&("C2".into(), Some(T1.into()), 20)));
}

#[tokio::test(start_paused = true)]
async fn unreads_caps_groups_and_messages() {
    let s = Shared {
        extra: 30,
        range_count: 30,
        ..Shared::default()
    };
    let r = start_with(s, store_at(None)).await;
    r.show(ViewKind::Unreads).await;
    let v = r.until(loaded).await;
    assert_eq!(groups(&v).len(), 25);
    assert!(groups(&v).iter().all(|g| g.rows.len() == 20));
    assert_eq!(r.s.ranges.lock().unwrap().len(), 25);
    let max = r.s.max_in_flight.load(Ordering::SeqCst);
    assert!(max > 1 && max <= 4, "{max} fetches at once");
}

#[tokio::test(start_paused = true)]
async fn unreads_group_mark_read_removes_group() {
    let r = start().await;
    r.show(ViewKind::Unreads).await;
    r.until(loaded).await;
    r.send(Command::MarkGroupRead {
        channel: "C1".into(),
    });
    let v = r.until(|v| groups(v).len() == 2).await;
    assert!(!row(&v, "C1").unread);
    assert!(groups(&v).iter().all(|g| g.channel != "C1"));
    r.settle().await;
    // Up to the newest of Slack's latest and the group's messages.
    assert_eq!(*r.s.marks.lock().unwrap(), [("C1".into(), T3.into())]);
}

/// Group ids of the shown Unreads view.
fn group_ids(v: &ViewState) -> Vec<String> {
    groups(v).iter().map(|g| g.channel.clone()).collect()
}

#[tokio::test(start_paused = true)]
async fn unreads_drops_group_on_remote_mark() {
    let r = start().await;
    r.show(ViewKind::Unreads).await;
    r.until(loaded).await;
    r.gw.send(GatewayEvent::Event(Event::Marked {
        channel: "C1".into(),
        ts: T3.into(),
        unread_count: Some(0),
        mention_count: Some(0),
    }))
    .unwrap();
    r.until(|v| group_ids(v) == ["C2", "D1"]).await;
}

#[tokio::test(start_paused = true)]
async fn unreads_drops_group_on_row_menu_mark_read() {
    let r = start().await;
    r.show(ViewKind::Unreads).await;
    r.until(loaded).await;
    r.send(Command::MarkRead {
        channel: "C1".into(),
    });
    r.until(|v| group_ids(v) == ["C2", "D1"]).await;
}

#[tokio::test(start_paused = true)]
async fn unreads_drops_group_on_leave() {
    let r = start().await;
    r.show(ViewKind::Unreads).await;
    r.until(loaded).await;
    r.send(Command::Leave {
        channel: "C1".into(),
    });
    r.until(|v| group_ids(v) == ["C2", "D1"]).await;
}

#[tokio::test(start_paused = true)]
async fn unreads_group_mark_failure_toasts() {
    let r = start().await;
    r.s.fail_marks.store(true, Ordering::SeqCst);
    r.show(ViewKind::Unreads).await;
    r.until(loaded).await;
    r.send(Command::MarkGroupRead {
        channel: "C1".into(),
    });
    let v = r.until(|v| v.toast.is_some()).await;
    assert_eq!(v.toast.as_ref().unwrap().text, "Could not mark as read.");
    assert_eq!(group_ids(&v), ["C2", "D1"]);
}

#[tokio::test(start_paused = true)]
async fn unreads_mark_all_read_empties_view_and_undo_restores() {
    let r = start().await;
    r.show(ViewKind::Unreads).await;
    r.until(loaded).await;
    r.send(Command::MarkAllRead);
    r.until(|v| v.view.is_some() && groups(v).is_empty()).await;
    r.send(Command::UndoMarkAllRead);
    let v = r.until(|v| groups(v).len() == 3).await;
    assert!(groups(&v).iter().all(|g| !g.rows.is_empty()));
}

#[tokio::test(start_paused = true)]
async fn unreads_messages_not_cached() {
    let path = std::env::temp_dir().join(format!("views-test-{}.sqlite", std::process::id()));
    let r = start_with(Shared::default(), store_at(Some(&path))).await;
    r.show(ViewKind::Unreads).await;
    r.until(loaded).await;
    r.settle().await;
    let other = Store::open(&path).unwrap();
    for id in ["C1", "C2", "D1"] {
        let cached: Vec<MessageRecord> = other.latest_messages(id, 100).unwrap();
        assert!(cached.is_empty(), "{id} cached {cached:?}");
    }
    drop(other);
    drop(r);
    for suffix in ["", "-wal", "-shm"] {
        let _ = std::fs::remove_file(format!("{}{suffix}", path.display()));
    }
}

#[tokio::test(start_paused = true)]
async fn threads_unread_first_then_newest() {
    let r = start().await;
    r.show(ViewKind::Threads).await;
    let v = r.until(|v| threads(v).len() == 3).await;
    assert_eq!(
        threads(&v),
        [(R3.into(), 2), (R2.into(), 2), (R1.into(), 0)]
    );
    let list = v.view.as_ref().unwrap().threads().unwrap();
    let item = &list.items[0];
    assert_eq!(item.root.ts, R3);
    // The 2 newest replies.
    let replies: Vec<&str> = item.replies.iter().map(|m| m.ts.as_str()).collect();
    assert_eq!(replies, [T2, T6]);
    assert_eq!(item.title, "#general");
    assert!(list.has_more);
}

#[tokio::test(start_paused = true)]
async fn threads_load_more_uses_last_latest_reply() {
    let r = start().await;
    r.show(ViewKind::Threads).await;
    r.until(|v| threads(v).len() == 3).await;
    r.send(Command::LoadMoreThreads);
    let v = r.until(|v| threads(v).len() == 4).await;
    // Paged from the last thread of Slack's page, not of the sorted list.
    assert_eq!(*r.s.thread_pages.lock().unwrap(), [None, Some(T4.into())]);
    assert!(!v.view.as_ref().unwrap().threads().unwrap().has_more);
    // No page left: nothing more is asked.
    r.send(Command::LoadMoreThreads);
    r.settle().await;
    assert_eq!(r.s.thread_pages.lock().unwrap().len(), 2);
}

#[tokio::test(start_paused = true)]
async fn opening_unread_thread_marks_it() {
    let r = start().await;
    r.show(ViewKind::Threads).await;
    r.until(|v| threads(v).len() == 3).await;
    r.send(Command::OpenThreadFromView {
        channel: "C1".into(),
        ts: R2.into(),
    });
    let v = r
        .until(|v| {
            v.view.is_none()
                && v.selected.as_deref() == Some("C1")
                && v.thread.as_ref().is_some_and(|t| t.root_ts == R2)
        })
        .await;
    assert!(v.thread.is_some());
    r.settle().await;
    assert_eq!(
        *r.s.thread_marks.lock().unwrap(),
        [("C1".into(), R2.into(), T4.into(), true)]
    );
    // A read thread is not marked again.
    r.show(ViewKind::Threads).await;
    r.until(|v| threads(v).contains(&(R2.into(), 0))).await;
    r.send(Command::OpenThreadFromView {
        channel: "C1".into(),
        ts: R1.into(),
    });
    r.until(|v| v.thread.as_ref().is_some_and(|t| t.root_ts == R1))
        .await;
    r.settle().await;
    assert_eq!(r.s.thread_marks.lock().unwrap().len(), 1);
}

#[tokio::test(start_paused = true)]
async fn dms_view_newest_first_with_preview() {
    let store = store_at(None);
    store
        .put_messages(
            "D2",
            &[MessageRecord {
                channel: "D2".into(),
                ts: T3.into(),
                user: Some(ME.into()),
                text: "cached _hello_".into(),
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
            }],
        )
        .unwrap();
    let r = start_with(Shared::default(), store).await;
    r.show_side(ViewKind::Dms).await;
    let dms = |v: &ViewState| -> Vec<(String, String)> {
        v.side.as_ref().map_or(vec![], |d| {
            d.dms()
                .iter()
                .map(|d| (d.id.clone(), d.preview.clone()))
                .collect()
        })
    };
    let v = r
        .until(|v| dms(v).len() == 3 && dms(v).iter().all(|d| !d.1.is_empty()))
        .await;
    assert_eq!(
        dms(&v),
        [
            ("D2".into(), "You: cached hello".into()),
            ("D1".into(), format!("hello @u1 D1 {T3}")),
            ("G1".into(), format!("hello @u1 G1 {T3}")),
        ]
    );
    let d1 = &v.side.as_ref().unwrap().dms()[1];
    assert!(d1.unread);
    assert_eq!(d1.name, "u1");
    // Cached previews are not fetched; the rest with one message each.
    let mut fetched = r.s.histories.lock().unwrap().clone();
    fetched.sort();
    assert_eq!(fetched, [("D1".into(), 1), ("G1".into(), 1)]);
    // Once per run.
    r.send(Command::OpenView(ViewKind::Home));
    r.until(|v| v.side.is_none()).await;
    r.show_side(ViewKind::Dms).await;
    r.settle().await;
    assert_eq!(r.s.histories.lock().unwrap().len(), 2);
}

#[tokio::test(start_paused = true)]
async fn demo_views_have_data() {
    let n = Arc::new(Notify::new());
    let notify = n.clone();
    let core = Core::start_demo_in_runtime(false, DemoWorkspace::Main, chrono_tz::UTC, move || {
        notify.notify_one()
    });
    core.send(Command::OpenView(ViewKind::Unreads));
    let v = until(&core, &n, loaded).await;
    let g = groups(&v);
    let channels = g
        .iter()
        .filter(|g| g.kind == ChannelKind::Channel || g.kind == ChannelKind::PrivateChannel)
        .count();
    assert!(channels >= 3, "{g:?}");
    assert!(g.iter().any(|g| g.mentions > 0));
    assert!(g.iter().all(|g| !g.rows.is_empty()));

    core.send(Command::OpenView(ViewKind::Threads));
    let v = until(&core, &n, |v| {
        v.view
            .as_ref()
            .and_then(|d| d.threads())
            .is_some_and(|t| t.items.len() == 3)
    })
    .await;
    let unread = threads(&v).iter().filter(|t| t.1 > 0).count();
    assert_eq!(unread, 2);

    core.send(Command::OpenView(ViewKind::Dms));
    let v = until(&core, &n, |v| {
        v.side.as_ref().is_some_and(|d| {
            d.kind == ViewKind::Dms
                && !d.dms().is_empty()
                && d.dms().iter().all(|r| !r.preview.is_empty())
        })
    })
    .await;
    assert!(v.side.as_ref().unwrap().dms().len() >= 3);
}

#[tokio::test(start_paused = true)]
async fn side_list_keeps_conversation_open_for_auto_mark() {
    let r = start().await;
    r.open("D1").await;
    let v = r.show_side(ViewKind::Dms).await;
    assert_eq!(v.selected.as_deref(), Some("D1"));
    // Option+Up/Down walk the side list's conversations.
    let dms: Vec<NavTarget> = v
        .side
        .as_ref()
        .unwrap()
        .dms()
        .iter()
        .map(|d| NavTarget::Conversation(d.id.clone()))
        .collect();
    assert_eq!(dms.len(), 3);
    assert_eq!(v.sidebar_order(), dms);
    r.send(Command::WindowFocus(true));
    r.send(Command::ViewedLatest {
        channel: "D1".into(),
    });
    tokio::time::sleep(Duration::from_secs(3)).await;
    let marks = r.s.marks.lock().unwrap().clone();
    assert!(marks.iter().any(|m| m.0 == "D1"), "{marks:?}");
    r.until(|v| !row(v, "D1").unread).await;
    // The open conversation's new message is seen: no notification.
    r.gw.send(GatewayEvent::Event(Event::Message {
        channel: "D1".into(),
        message: msg(T6, "U1", "are you there"),
    }))
    .unwrap();
    r.settle().await;
    assert!(r.core.take_notifications().is_empty());
}

#[tokio::test(start_paused = true)]
async fn pane_view_over_side_list_keeps_side() {
    let r = start().await;
    r.open("C1").await;
    r.show_side(ViewKind::Dms).await;
    let v = r.show(ViewKind::Unreads).await;
    assert_eq!(side(&v), Some(ViewKind::Dms));
    // The pane view hides the conversation: nothing auto-marks it.
    r.send(Command::ViewedLatest {
        channel: "C1".into(),
    });
    tokio::time::sleep(Duration::from_secs(3)).await;
    assert!(r.s.marks.lock().unwrap().is_empty());
    // Another side list closes the pane view.
    let v = r.show_side(ViewKind::Activity(ActivityFilter::All)).await;
    assert_eq!(v.selected.as_deref(), Some("C1"));
    // Home closes both.
    r.send(Command::OpenView(ViewKind::Home));
    let v = r.until(|v| v.view.is_none() && v.side.is_none()).await;
    assert_eq!(v.selected.as_deref(), Some("C1"));
}

#[tokio::test(start_paused = true)]
async fn opening_conversation_closes_pane_view_keeps_side() {
    let r = start().await;
    r.open("C1").await;
    r.show_side(ViewKind::Dms).await;
    r.show(ViewKind::Threads).await;
    let v = r.open("D2").await;
    assert_eq!(side(&v), Some(ViewKind::Dms));
    assert!(v.view.is_none());
    // The side list is built once until its inputs change.
    let before = v.side.clone().unwrap();
    r.gw.send(GatewayEvent::Event(Event::UserTyping {
        channel: "D2".into(),
        user: "U2".into(),
        thread_ts: None,
    }))
    .unwrap();
    let v = r.until(|v| !v.typing.is_empty()).await;
    assert!(Arc::ptr_eq(&before, v.side.as_ref().unwrap()));
}

#[tokio::test(start_paused = true)]
async fn history_restores_side_list() {
    let r = start().await;
    r.open("C1").await;
    r.show_side(ViewKind::Dms).await;
    r.open("D1").await;
    r.send(Command::OpenView(ViewKind::Home));
    r.until(|v| v.side.is_none()).await;
    // Back to D1 as it was shown: beside the DMs list.
    r.send(Command::Back);
    let v = r.until(|v| side(v) == Some(ViewKind::Dms)).await;
    assert_eq!(v.selected.as_deref(), Some("D1"));
    r.send(Command::Back);
    r.send(Command::Back);
    // C1 was opened beside the channel sidebar.
    let v = r
        .until(|v| v.side.is_none() && v.selected.as_deref() == Some("C1"))
        .await;
    assert!(!v.can_back);
    r.send(Command::Forward);
    let v = r.until(|v| side(v) == Some(ViewKind::Dms)).await;
    assert_eq!(v.selected.as_deref(), Some("C1"));
    assert!(v.view.is_none());
}
