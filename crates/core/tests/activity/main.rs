//! The Activity view (D8): filters, hydrated items, mark read, clear, the badge, paging,
//! opening an item, and live thread marks. A fake source and a channel-fed gateway; paused
//! tokio time, no network.

use slack_api::{
    ActivityEntry, ActivityItem as ApiItem, ActivityKind as ApiKind, ActivityPage, AuthTest,
    Conversation, ConversationCounts, ConversationKind as ConvKind, Counts, Event, GatewayEvent,
    HistoryPage, Message, Team, ThreadCounts, ThreadSummary, ThreadsView, User, UserBoot,
};
use slack_core::*;
use slack_store::{Store, WorkspaceRecord};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};
use tokio::sync::{Notify, Semaphore};

const ME: &str = "U0";
const T1: &str = "1700000100.000000";
const T2: &str = "1700000200.000000";
const T3: &str = "1700000300.000000";
const R1: &str = "1700000010.000000";
const R2: &str = "1700000020.000000";
const ALL: &str = "at_user,at_user_group,at_channel,at_everyone,keyword,thread_v2,message_reaction";
const MENTIONS: &str = "at_user,at_user_group,at_channel,at_everyone,keyword";
const KEY_M: &str = "at_user-C1-T3";
const KEY_T: &str = "thread_v2-C1-R1";
const KEY_R: &str = "message_reaction-C1-T1";
const KEY_M2: &str = "at_channel-C1-R2";

/// The `message_ids` of one `messages_list` call: (channel, timestamps).
type Ids = Vec<(String, Vec<String>)>;

#[derive(Default)]
struct Shared {
    /// (types, cursor, limit) of `activity_feed` calls.
    feeds: Mutex<Vec<(String, Option<String>, u32)>>,
    /// The ids of `messages_list` calls.
    lists: Mutex<Vec<Ids>>,
    /// While set, `activity_mark` waits here before Slack has it.
    mark_gate: Mutex<Option<Arc<Semaphore>>>,
    /// `activity_mark` calls.
    marks: Mutex<Vec<(Vec<ActivityEntry>, bool)>>,
    fail_mark: AtomicBool,
    /// The next `activity_mark` fails with this.
    mark_error: Mutex<Option<slack_api::Error>>,
    /// Keys marked read: the next feed shows them read.
    read: Mutex<Vec<String>>,
    /// Newer items at the top of page 1, as Slack adds them.
    extra: Mutex<Vec<ApiItem>>,
    fail_feed: AtomicBool,
    fail_list: AtomicBool,
    /// Every listed message is a `/me` one.
    me: AtomicBool,
    /// While set, a feed call takes its page, says so on `feed_entered`, then waits here.
    feed_gate: Mutex<Option<Arc<Semaphore>>>,
    /// Pages in place of the usual ones, with cursors `p1`, `p2` and on.
    pages: Vec<Vec<ApiItem>>,
    feed_entered: Notify,
    /// Boot's `vip_users`.
    vips: &'static str,
}

struct Fake {
    s: Arc<Shared>,
    realtime: Mutex<Option<Realtime>>,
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
        avatar_url: Some(format!("https://avatars.slack-edge.com/{id}.png")),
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

fn counts(id: &str) -> ConversationCounts {
    ConversationCounts {
        id: id.into(),
        has_unreads: false,
        mention_count: 0,
        latest: Some(T3.into()),
        last_read: Some(T3.into()),
    }
}

fn item(key: &str, item_type: &str, ts: &str, unread: bool) -> ApiItem {
    ApiItem {
        key: key.into(),
        feed_ts: ts.into(),
        is_unread: unread,
        item_type: item_type.into(),
        kind: ApiKind::parse(item_type),
        channel: Some("C1".into()),
        ts: Some(ts.into()),
        thread_ts: None,
        author: None,
        reaction: None,
        reactor: None,
        unread_replies: 0,
    }
}

/// The feed: a mention by an unknown user, an unread thread, a reaction to my message, and
/// on the second page an older channel mention.
fn feed_items(cursor: Option<&str>) -> (Vec<ApiItem>, Option<String>) {
    if cursor.is_some() {
        return (vec![item(KEY_M2, "at_channel", R2, false)], None);
    }
    let mut m = item(KEY_M, "at_user", T3, true);
    m.author = Some("U9".into());
    let mut t = item(KEY_T, "thread_v2", T2, true);
    t.thread_ts = Some(R1.into());
    t.unread_replies = 2;
    let mut r = item(KEY_R, "message_reaction", T1, false);
    r.author = Some(ME.into());
    r.reaction = Some("tada".into());
    r.reactor = Some("U2".into());
    (vec![m, t, r], Some("c2".into()))
}

fn body(ts: &str) -> Option<Message> {
    Some(match ts {
        T3 => msg(T3, "U9", "hey <@U0> look"),
        T2 => {
            let mut m = msg(T2, "U1", "a reply");
            m.thread_ts = Some(R1.into());
            m
        }
        T1 => msg(T1, ME, "my message"),
        R2 => msg(R2, "U1", "<!channel> all hands"),
        _ => return None,
    })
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
            sidebar_behavior: None,
            enterprise_id: None,
            notify_prefs: [("vip_users".to_string(), self.s.vips.into())]
                .into_iter()
                .collect(),
        })
    }
    async fn counts(&self) -> slack_api::Result<Counts> {
        Ok(Counts {
            channels: vec![counts("C1")],
            mpims: vec![],
            ims: vec![counts("D1")],
            threads: ThreadCounts {
                has_unreads: true,
                mention_count: 0,
            },
        })
    }
    async fn conversation_history(
        &self,
        _: &str,
        _: u32,
        _: Option<&str>,
    ) -> slack_api::Result<HistoryPage> {
        Ok(HistoryPage {
            messages: [T3, T1].into_iter().filter_map(body).collect(),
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
        self.conversation_history("C1", 0, None).await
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
    async fn threads_view(&self, _: Option<&str>, _: u32) -> slack_api::Result<ThreadsView> {
        let mut root = msg(R1, "U1", "root");
        root.thread_ts = Some(R1.into());
        root.reply_count = 1;
        root.latest_reply = Some(T2.into());
        let reply = body(T2).unwrap();
        Ok(ThreadsView {
            threads: vec![ThreadSummary {
                channel: "C1".into(),
                root,
                last_read: Some(R1.into()),
                subscribed: true,
                latest_replies: vec![reply.clone()],
                unread_replies: Some(vec![reply]),
            }],
            has_more: false,
            max_ts: Some(T2.into()),
            total_unread_replies: 1,
            new_threads_count: 0,
        })
    }
    async fn activity_feed(
        &self,
        types: &[&str],
        cursor: Option<&str>,
        limit: u32,
    ) -> slack_api::Result<ActivityPage> {
        self.s
            .feeds
            .lock()
            .unwrap()
            .push((types.join(","), cursor.map(Into::into), limit));
        if self.s.fail_feed.load(Ordering::SeqCst) {
            return Err(slack_api::Error::Slack {
                code: "internal_error".into(),
            });
        }
        let read = self.s.read.lock().unwrap().clone();
        let (mut items, next_cursor) = match self.s.pages.len() {
            0 => feed_items(cursor),
            count => {
                let at = cursor.map_or(0, |c| c[1..].parse::<usize>().unwrap());
                let next = (at + 1 < count).then(|| format!("p{}", at + 1));
                (self.s.pages[at].clone(), next)
            }
        };
        if cursor.is_none() {
            items.splice(0..0, self.s.extra.lock().unwrap().iter().cloned());
        }
        let items = items
            .into_iter()
            .filter(|i| types.contains(&i.item_type.as_str()))
            .map(|mut i| {
                i.is_unread &= !read.contains(&i.key);
                i
            })
            .collect();
        let gate = self.s.feed_gate.lock().unwrap().clone();
        if let Some(gate) = gate {
            self.s.feed_entered.notify_one();
            gate.acquire().await.unwrap().forget();
        }
        Ok(ActivityPage { items, next_cursor })
    }
    async fn activity_mark(&self, entries: &[ActivityEntry], read: bool) -> slack_api::Result<()> {
        self.s.marks.lock().unwrap().push((entries.to_vec(), read));
        let gate = self.s.mark_gate.lock().unwrap().clone();
        if let Some(gate) = gate {
            gate.acquire().await.unwrap().forget();
        }
        if let Some(e) = self.s.mark_error.lock().unwrap().take() {
            return Err(e);
        }
        if self.s.fail_mark.load(Ordering::SeqCst) {
            return Err(slack_api::Error::Slack {
                code: "internal_error".into(),
            });
        }
        if read {
            let mut r = self.s.read.lock().unwrap();
            r.extend(entries.iter().map(|e| e.key.clone()));
        }
        Ok(())
    }
    async fn messages_list(
        &self,
        ids: &[(String, Vec<String>)],
    ) -> slack_api::Result<HashMap<String, Vec<Message>>> {
        self.s.lists.lock().unwrap().push(ids.to_vec());
        if self.s.fail_list.load(Ordering::SeqCst) {
            return Err(slack_api::Error::Slack {
                code: "internal_error".into(),
            });
        }
        let me = self.s.me.load(Ordering::SeqCst);
        let body = |t: &String| {
            let mut m = body(t)?;
            m.subtype = me.then(|| "me_message".into()).or(m.subtype);
            Some(m)
        };
        Ok(ids
            .iter()
            .map(|(c, ts)| (c.clone(), ts.iter().filter_map(body).collect()))
            .collect())
    }
    fn realtime(&self, _: &str) -> Option<Realtime> {
        self.realtime.lock().unwrap().take()
    }
}

fn store() -> Store {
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

    /// Shows Activity with `filter` and waits for `n` items.
    async fn activity(&self, filter: ActivityFilter, n: usize) -> Arc<ViewState> {
        self.send(Command::OpenView(ViewKind::Activity(filter)));
        self.until(|v| {
            list(v).is_some_and(|l| {
                l.filter == filter
                    && l.items.len() == n
                    && l.items.iter().all(|i| i.message.is_some())
            }) && v.side.as_ref().unwrap().state == ViewStatus::Ready
        })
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

fn list(v: &ViewState) -> Option<&ActivityList> {
    v.side.as_ref()?.activity()
}

fn item_of<'a>(v: &'a ViewState, key: &str) -> Option<&'a ActivityItem> {
    list(v)?.items.iter().find(|i| i.key == key)
}

fn unread_of(v: &ViewState, key: &str) -> Option<bool> {
    item_of(v, key).map(|i| i.unread)
}

async fn start_with(s: Shared) -> Run {
    let (tx, rx) = unbounded_channel();
    let s = Arc::new(s);
    let f = Fake {
        s: s.clone(),
        realtime: Mutex::new(Some(Realtime::from_channel(rx))),
    };
    let n = Arc::new(Notify::new());
    let notify = n.clone();
    let core = Core::start_in_runtime(
        store(),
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
    start_with(Shared::default()).await
}

mod filters;
mod items;
mod live;
