//! Views (Unreads, Threads, DMs), the top group items and how a shown view hides the open
//! conversation, against a fake source and a channel-fed gateway. Paused tokio time, no network.

use slack_api::{
    AuthTest, Conversation, ConversationCounts, ConversationKind as ApiKind, Counts, Event,
    GatewayEvent, HistoryPage, Message, Team, ThreadCounts, ThreadSummary, ThreadsView, User,
    UserBoot,
};
use slack_core::*;
use slack_store::{MessageRecord, SectionRecord, Store, WorkspaceRecord};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};
use tokio::sync::{Notify, Semaphore};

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
    /// G1 is unread too, and the latest messages differ.
    varied: bool,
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
    /// The next `thread_mark` fails with this.
    thread_mark_error: Mutex<Option<slack_api::Error>>,
    /// Threads marked read: their next `getView` shows no unread reply.
    read_threads: Mutex<HashSet<String>>,
    /// `conversations.mark` fails.
    fail_marks: AtomicBool,
    /// `getView` threads lack the `unread_replies` key, as real ones do.
    no_unread_key: AtomicBool,
    /// Calls that change a message, as "react C1 <ts> <name>".
    writes: Mutex<Vec<String>>,
    /// Those calls are refused.
    refuse: AtomicBool,
    /// `post_message` lands, with [`POSTED`] as its ts. Else it is refused.
    posts_land: AtomicBool,
    /// While set, the call waits for a permit after it read its answer.
    post_gate: Gate,
    threads_gate: Gate,
    replies_gate: Gate,
    delete_gate: Gate,
    mark_gate: Gate,
    /// Replies posted while nobody listened, by root: `getView` names them too.
    gap: Mutex<HashMap<String, Vec<Message>>>,
    /// The first page of `getView` is the whole list. A gap reply to R4 adds it to that page.
    whole: AtomicBool,
    /// Read cursors moved elsewhere meanwhile, by root.
    read_to: Mutex<HashMap<String, String>>,
    /// What `replies` answers, by root.
    replies: Mutex<HashMap<String, Vec<Message>>>,
}

type Gate = Mutex<Option<Arc<Semaphore>>>;

/// The ts of the message `post_message` makes.
const POSTED: &str = "1700000900.000000";

async fn pass(gate: &Gate) {
    let gate = gate.lock().unwrap().clone();
    if let Some(gate) = gate {
        gate.acquire().await.unwrap().forget();
    }
}

fn hold(gate: &Gate) {
    *gate.lock().unwrap() = Some(Arc::new(Semaphore::new(0)));
}

fn release(gate: &Gate) {
    if let Some(gate) = gate.lock().unwrap().take() {
        gate.add_permits(10);
    }
}

impl Shared {
    fn write(&self, call: String) -> slack_api::Result<()> {
        self.writes.lock().unwrap().push(call);
        match self.refuse.load(Ordering::SeqCst) {
            true => Err(slack_api::Error::Slack { code: "no".into() }),
            false => Ok(()),
        }
    }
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
        reply_users: Vec::new(),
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
        unread_replies: Some(if unread {
            replies[1..].to_vec()
        } else {
            vec![]
        }),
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
            sidebar_behavior: None,
            enterprise_id: None,
            notify_prefs: Default::default(),
        })
    }
    async fn counts(&self) -> slack_api::Result<Counts> {
        let mut channels = vec![
            counts("C1", true, 0, if self.s.varied { T4 } else { T3 }),
            counts("C2", true, 2, T3),
            counts("C3", false, 0, T1),
        ];
        for i in 0..self.s.extra {
            channels.push(counts(&format!("X{i:02}"), true, 0, T3));
        }
        Ok(Counts {
            channels,
            mpims: vec![counts(
                "G1",
                self.s.varied,
                0,
                if self.s.varied { T5 } else { T1 },
            )],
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
        root: &str,
        _: u32,
        _: Option<&str>,
    ) -> slack_api::Result<HistoryPage> {
        let messages = self.s.replies.lock().unwrap().get(root).cloned();
        pass(&self.s.replies_gate).await;
        Ok(HistoryPage {
            messages: messages.unwrap_or_default(),
            has_more: false,
            next_cursor: None,
        })
    }
    async fn post_message(
        &self,
        channel: &str,
        text: &str,
        thread_ts: Option<&str>,
        _: bool,
    ) -> slack_api::Result<Message> {
        let to = thread_ts.unwrap_or_default();
        let _ = self.s.write(format!("post {channel} {to} {text}"));
        pass(&self.s.post_gate).await;
        if !self.s.posts_land.load(Ordering::SeqCst) {
            return Err(slack_api::Error::Slack { code: "no".into() });
        }
        Ok(Message {
            thread_ts: thread_ts.map(Into::into),
            ..msg(POSTED, ME, text)
        })
    }
    async fn update_message(&self, c: &str, ts: &str, text: &str) -> slack_api::Result<()> {
        self.s.write(format!("edit {c} {ts} {text}"))
    }
    async fn delete_message(&self, c: &str, ts: &str) -> slack_api::Result<()> {
        let answer = self.s.write(format!("delete {c} {ts}"));
        pass(&self.s.delete_gate).await;
        answer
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
    async fn delete_section(&self, _: &str) -> slack_api::Result<()> {
        Ok(())
    }
    async fn set_star(&self, _: &str, _: bool) -> slack_api::Result<()> {
        Ok(())
    }
    async fn add_reaction(&self, c: &str, ts: &str, name: &str) -> slack_api::Result<()> {
        self.s.write(format!("react {c} {ts} {name}"))
    }
    async fn remove_reaction(&self, c: &str, ts: &str, name: &str) -> slack_api::Result<()> {
        self.s.write(format!("unreact {c} {ts} {name}"))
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
        let no_key = self.s.no_unread_key.load(Ordering::SeqCst);
        let t = |root: &str, latest: &str, unread: bool| {
            let mut t = thread(root, latest, unread && !read.contains(root));
            if let Some(gap) = self.s.gap.lock().unwrap().get(root) {
                t.root.reply_count += gap.len() as u32;
                t.root.latest_reply = gap.last().map(|m| m.ts.clone());
                t.latest_replies.extend(gap.iter().cloned());
                if let Some(unread) = &mut t.unread_replies {
                    unread.extend(gap.iter().cloned());
                }
            }
            if let Some(read) = self.s.read_to.lock().unwrap().get(root) {
                t.last_read = Some(read.clone());
                t.unread_replies = t.unread_replies.map(|_| Vec::new());
            }
            if no_key {
                t.unread_replies = None;
            }
            t
        };
        // Slack's order: newest latest reply first.
        let (threads, has_more) = match current_ts {
            None => {
                let mut page = vec![t(R3, T6, true), t(R1, T5, false), t(R2, T4, true)];
                if self.s.gap.lock().unwrap().contains_key(R4) {
                    page.insert(0, t(R4, T3, true));
                }
                (page, !self.s.whole.load(Ordering::SeqCst))
            }
            Some(_) => (vec![t(R4, T3, false)], false),
        };
        pass(&self.s.threads_gate).await;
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
        let refused = self.s.thread_mark_error.lock().unwrap().take();
        pass(&self.s.mark_gate).await;
        if let Some(e) = refused {
            return Err(e);
        }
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

/// Group ids of the shown Unreads view.
fn group_ids(v: &ViewState) -> Vec<String> {
    groups(v).iter().map(|g| g.channel.clone()).collect()
}

mod history;
mod live_threads;
mod side_list;
mod switching;
mod threads_dms;
mod unreads;
