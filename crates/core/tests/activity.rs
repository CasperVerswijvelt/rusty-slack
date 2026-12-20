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
    /// `activity_mark` calls.
    marks: Mutex<Vec<(Vec<ActivityEntry>, bool)>>,
    fail_mark: AtomicBool,
    /// Keys marked read: the next feed shows them read.
    read: Mutex<Vec<String>>,
    /// Newer items at the top of page 1, as Slack adds them.
    extra: Mutex<Vec<ApiItem>>,
    fail_feed: AtomicBool,
    fail_list: AtomicBool,
    /// While set, a feed call takes its page, says so on `feed_entered`, then waits here.
    feed_gate: Mutex<Option<Arc<Semaphore>>>,
    feed_entered: Notify,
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
            notify_prefs: Default::default(),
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
                unread_replies: vec![reply],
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
        let (mut items, next_cursor) = feed_items(cursor);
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
        Ok(ids
            .iter()
            .map(|(c, ts)| (c.clone(), ts.iter().filter_map(|t| body(t)).collect()))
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

#[tokio::test(start_paused = true)]
async fn activity_filters_send_types() {
    let r = start().await;
    r.s.feeds.lock().unwrap().clear();
    r.activity(ActivityFilter::All, 3).await;
    r.activity(ActivityFilter::Mentions, 1).await;
    r.activity(ActivityFilter::Threads, 1).await;
    r.activity(ActivityFilter::Reactions, 1).await;
    let v = r.activity(ActivityFilter::All, 3).await;
    assert_eq!(list(&v).unwrap().items.len(), 3);
    let feeds = r.s.feeds.lock().unwrap().clone();
    let types: Vec<&str> = feeds.iter().map(|f| f.0.as_str()).collect();
    // Switching filter loads again.
    assert_eq!(types, [ALL, MENTIONS, "thread_v2", "message_reaction", ALL]);
    assert!(feeds.iter().all(|f| f.1.is_none() && f.2 == 30));
}

#[tokio::test(start_paused = true)]
async fn activity_items_hydrated_with_messages() {
    let r = start().await;
    let v = r.activity(ActivityFilter::All, 3).await;
    let items = &list(&v).unwrap().items;
    let kinds: Vec<ActivityKind> = items.iter().map(|i| i.kind).collect();
    assert_eq!(
        kinds,
        [
            ActivityKind::Mention,
            ActivityKind::Thread,
            ActivityKind::Reaction
        ]
    );
    let m = &items[0];
    // The unknown author is fetched.
    assert_eq!(m.actor.as_deref(), Some("U9"));
    assert_eq!(m.actor_name, "u9");
    assert!(m.actor_avatar.is_some());
    assert_eq!(m.channel, "C1");
    assert_eq!(m.title, "#general");
    assert_eq!(m.ts, T3);
    assert!(m.unread);
    assert!(!m.time_label.is_empty());
    let row = m.message.as_ref().unwrap();
    assert_eq!(row.author, "u9");
    assert!(
        row.spans
            .iter()
            .any(|s| matches!(s, Span::UserMention { is_self: true, .. }))
    );
    let t = &items[1];
    assert_eq!(t.thread_ts.as_deref(), Some(R1));
    assert_eq!(t.unread_replies, 2);
    assert_eq!(t.actor_name, "u1");
    // The reactor, not the author of the message.
    let re = &items[2];
    assert_eq!(re.actor.as_deref(), Some("U2"));
    assert_eq!(re.reaction.as_deref(), Some("tada"));
    assert!(re.message.as_ref().unwrap().is_own);
    // One call per page, grouped by channel.
    let lists = r.s.lists.lock().unwrap().clone();
    let last = lists.last().unwrap();
    assert_eq!(last.len(), 1);
    assert_eq!(last[0].0, "C1");
    let mut ts = last[0].1.clone();
    ts.sort();
    assert_eq!(ts, [T1, T2, T3]);
}

#[tokio::test(start_paused = true)]
async fn activity_mark_read_sends_entry() {
    let r = start().await;
    r.activity(ActivityFilter::All, 3).await;
    r.send(Command::ActivityMarkRead {
        key: KEY_M.into(),
        read: true,
    });
    r.until(|v| unread_of(v, KEY_M) == Some(false)).await;
    r.settle().await;
    let entry = ActivityEntry {
        item_type: "at_user".into(),
        key: KEY_M.into(),
        feed_ts: T3.into(),
    };
    assert_eq!(*r.s.marks.lock().unwrap(), [(vec![entry.clone()], true)]);
    // And back to unread.
    r.send(Command::ActivityMarkRead {
        key: KEY_M.into(),
        read: false,
    });
    r.until(|v| unread_of(v, KEY_M) == Some(true)).await;
    r.settle().await;
    assert_eq!(r.s.marks.lock().unwrap()[1], (vec![entry], false));
}

#[tokio::test(start_paused = true)]
async fn activity_mark_failure_restores_and_toasts() {
    let r = start().await;
    r.s.fail_mark.store(true, Ordering::SeqCst);
    r.activity(ActivityFilter::All, 3).await;
    r.send(Command::ActivityMarkRead {
        key: KEY_M.into(),
        read: true,
    });
    let v = r.until(|v| v.toast.is_some()).await;
    assert_eq!(unread_of(&v, KEY_M), Some(true));
    assert_eq!(v.toast.as_ref().unwrap().text, "Could not mark as read.");
    assert_eq!(v.activity_unread, 2);
}

#[tokio::test(start_paused = true)]
async fn activity_clear_hides_until_restart() {
    let r = start().await;
    r.activity(ActivityFilter::All, 3).await;
    r.send(Command::ActivityClear { key: KEY_M.into() });
    let v = r.until(|v| item_of(v, KEY_M).is_none()).await;
    assert_eq!(list(&v).unwrap().items.len(), 2);
    r.settle().await;
    let marks = r.s.marks.lock().unwrap().clone();
    assert_eq!(marks.len(), 1);
    assert_eq!(marks[0].0[0].key, KEY_M);
    assert!(marks[0].1);
    // Loading again keeps it hidden.
    r.send(Command::OpenView(ViewKind::Home));
    r.until(|v| v.side.is_none()).await;
    r.activity(ActivityFilter::Mentions, 0).await;
    r.activity(ActivityFilter::All, 2).await;
    // A new run shows it again.
    drop(r);
    let r = start().await;
    let v = r.activity(ActivityFilter::All, 3).await;
    assert!(item_of(&v, KEY_M).is_some());
}

#[tokio::test(start_paused = true)]
async fn activity_badge_counts_unread() {
    let r = start().await;
    // Loaded once after the first sync, without opening the view.
    let v = r.until(|v| v.activity_unread == 2).await;
    assert!(v.side.is_none());
    assert_eq!(r.s.feeds.lock().unwrap()[0].0, ALL);
    r.activity(ActivityFilter::All, 3).await;
    r.send(Command::ActivityMarkRead {
        key: KEY_T.into(),
        read: true,
    });
    r.until(|v| v.activity_unread == 1).await;
    r.send(Command::ActivityClear { key: KEY_M.into() });
    r.until(|v| v.activity_unread == 0).await;
}

#[tokio::test(start_paused = true)]
async fn activity_load_more_uses_cursor() {
    let r = start().await;
    let v = r.activity(ActivityFilter::All, 3).await;
    assert!(list(&v).unwrap().has_more);
    r.s.feeds.lock().unwrap().clear();
    r.send(Command::LoadMoreActivity);
    let v = r
        .until(|v| list(v).is_some_and(|l| l.items.len() == 4))
        .await;
    let l = list(&v).unwrap();
    assert_eq!(l.items[3].key, KEY_M2);
    assert!(l.items[3].message.is_some());
    assert!(!l.has_more);
    assert_eq!(
        *r.s.feeds.lock().unwrap(),
        [(ALL.to_string(), Some("c2".to_string()), 30)]
    );
    // No page left.
    r.send(Command::LoadMoreActivity);
    r.settle().await;
    assert_eq!(r.s.feeds.lock().unwrap().len(), 1);
}

#[tokio::test(start_paused = true)]
async fn open_activity_item_marks_and_opens() {
    let r = start().await;
    r.activity(ActivityFilter::All, 3).await;
    r.send(Command::OpenActivityItem { key: KEY_M.into() });
    let v = r.until(|v| v.selected.as_deref() == Some("C1")).await;
    assert_eq!(v.highlight, Some(("C1".into(), T3.into())));
    // The list stays beside the conversation (D21).
    assert!(list(&v).is_some());
    r.settle().await;
    assert_eq!(r.s.marks.lock().unwrap()[0].0[0].key, KEY_M);
    // A thread item opens its thread pane.
    r.activity(ActivityFilter::All, 3).await;
    r.send(Command::OpenActivityItem { key: KEY_T.into() });
    r.until(|v| v.view.is_none() && v.thread.as_ref().is_some_and(|t| t.root_ts == R1))
        .await;
    r.settle().await;
    let marks = r.s.marks.lock().unwrap().clone();
    assert_eq!(marks.len(), 2);
    assert_eq!(marks[1].0[0].key, KEY_T);
    // Back steps to the list's own entry.
    r.send(Command::Back);
    r.until(|v| {
        v.side
            .as_ref()
            .is_some_and(|d| d.kind == ViewKind::Activity(ActivityFilter::All))
            && v.can_forward
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn thread_marked_event_clears_thread_unread() {
    let r = start().await;
    assert!(r.core.view().top_items[1].bold);
    r.send(Command::OpenView(ViewKind::Threads));
    let unread = |v: &ViewState| {
        v.view
            .as_ref()
            .and_then(|d| d.threads())
            .and_then(|t| t.items.first())
            .map(|i| i.unread)
    };
    r.until(|v| unread(v) == Some(1)).await;
    r.gw.send(GatewayEvent::Event(Event::ThreadMarked {
        channel: "C1".into(),
        thread_ts: R1.into(),
        last_read: Some(T2.into()),
    }))
    .unwrap();
    let v = r.until(|v| unread(v) == Some(0)).await;
    assert!(!v.top_items[1].bold);
    // Marked unread again elsewhere.
    r.gw.send(GatewayEvent::Event(Event::ThreadMarked {
        channel: "C1".into(),
        thread_ts: R1.into(),
        last_read: Some(R1.into()),
    }))
    .unwrap();
    let v = r.until(|v| unread(v) == Some(1)).await;
    assert!(v.top_items[1].bold);
}

#[tokio::test(start_paused = true)]
async fn demo_activity_has_all_kinds() {
    let n = Arc::new(Notify::new());
    let notify = n.clone();
    let core = Core::start_demo_in_runtime(false, DemoWorkspace::Main, chrono_tz::UTC, move || {
        notify.notify_one()
    });
    core.send(Command::OpenView(ViewKind::Activity(ActivityFilter::All)));
    let v = until(&core, &n, |v| {
        list(v).is_some_and(|l| l.items.len() == 6 && l.items.iter().all(|i| i.message.is_some()))
    })
    .await;
    let items = &list(&v).unwrap().items;
    for kind in [
        ActivityKind::Mention,
        ActivityKind::Thread,
        ActivityKind::Reaction,
    ] {
        assert!(items.iter().any(|i| i.kind == kind), "{kind:?} missing");
    }
    assert_eq!(items.iter().filter(|i| i.unread).count(), 3);
    assert!(
        items
            .iter()
            .all(|i| !i.title.is_empty() && !i.actor_name.is_empty())
    );
    assert_eq!(v.activity_unread, 3);
    let key = items.iter().find(|i| i.unread).unwrap().key.clone();
    core.send(Command::ActivityMarkRead { key, read: true });
    let v = until(&core, &n, |v| v.activity_unread == 2).await;
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert!(core.view().toast.is_none(), "{:?}", v.toast);
    // Each filter has its kind.
    core.send(Command::OpenView(ViewKind::Activity(
        ActivityFilter::Reactions,
    )));
    let v = until(&core, &n, |v| {
        list(v).is_some_and(|l| l.filter == ActivityFilter::Reactions && !l.items.is_empty())
            && v.side.as_ref().unwrap().state == ViewStatus::Ready
    })
    .await;
    assert!(
        list(&v)
            .unwrap()
            .items
            .iter()
            .all(|i| i.kind == ActivityKind::Reaction)
    );
}

/// A live message in #general, newer than its read cursor.
fn live(ts: &str, text: &str) -> GatewayEvent {
    GatewayEvent::Event(Event::Message {
        channel: "C1".into(),
        message: msg(ts, "U1", text),
    })
}

/// The live timestamp `n`, after everything the fake already has.
fn live_ts(n: u32) -> String {
    format!("17000004{n:02}.000000")
}

/// Puts a new unread mention at the top of the fake's page 1.
fn new_mention(r: &Run, n: u32) -> String {
    let ts = live_ts(n);
    let key = format!("at_user-C1-{ts}");
    let mut i = item(&key, "at_user", &ts, true);
    i.author = Some("U1".into());
    r.s.extra.lock().unwrap().insert(0, i);
    key
}

fn feed_calls(r: &Run) -> usize {
    r.s.feeds.lock().unwrap().len()
}

#[tokio::test(start_paused = true)]
async fn mention_event_refreshes_activity_badge() {
    let r = start().await;
    r.until(|v| v.activity_unread == 2).await;
    new_mention(&r, 1);
    r.gw.send(live(&live_ts(1), "hey <@U0>")).unwrap();
    r.until(|v| v.activity_unread == 3).await;
}

#[tokio::test(start_paused = true)]
async fn activity_badge_refresh_is_coalesced() {
    let r = start().await;
    r.until(|v| v.activity_unread == 2).await;
    let before = feed_calls(&r);
    for n in 1..=5 {
        new_mention(&r, n);
        r.gw.send(live(&live_ts(n), "hey <@U0>")).unwrap();
    }
    r.until(|v| v.activity_unread == 7).await;
    tokio::time::sleep(Duration::from_secs(30)).await;
    assert_eq!(feed_calls(&r), before + 1);
    // Mentions while a reload waits out the window: one more after it, not one each.
    let before = feed_calls(&r);
    for n in 6..=8 {
        new_mention(&r, n);
        r.gw.send(live(&live_ts(n), "hey <@U0>")).unwrap();
        tokio::time::sleep(Duration::from_secs(3)).await;
    }
    r.until(|v| v.activity_unread == 10).await;
    tokio::time::sleep(Duration::from_secs(30)).await;
    assert_eq!(feed_calls(&r), before + 2);
}

#[tokio::test(start_paused = true)]
async fn plain_message_does_not_refresh_activity() {
    let r = start().await;
    r.until(|v| v.activity_unread == 2).await;
    let before = feed_calls(&r);
    r.gw.send(live(&live_ts(1), "just chatting")).unwrap();
    r.until(|v| {
        v.sections
            .iter()
            .flat_map(|s| &s.rows)
            .any(|c| c.id == "C1" && c.unread)
    })
    .await;
    tokio::time::sleep(Duration::from_secs(30)).await;
    assert_eq!(feed_calls(&r), before);
}

#[tokio::test(start_paused = true)]
async fn badge_refresh_keeps_loaded_pages() {
    let r = start().await;
    r.activity(ActivityFilter::All, 3).await;
    r.send(Command::LoadMoreActivity);
    r.until(|v| list(v).is_some_and(|l| l.items.len() == 4 && !l.has_more))
        .await;
    let key = new_mention(&r, 1);
    r.gw.send(live(&live_ts(1), "hey <@U0>")).unwrap();
    let v = r
        .until(|v| list(v).is_some_and(|l| l.items.len() == 5))
        .await;
    let l = list(&v).unwrap();
    // Newest first, the second page kept, no page left to load.
    assert_eq!(l.items[0].key, key);
    assert_eq!(l.items[4].key, KEY_M2);
    assert!(!l.has_more);
    assert_eq!(v.activity_unread, 3);
}

#[tokio::test(start_paused = true)]
async fn badge_refresh_keeps_a_read_mark_made_during_it() {
    let r = start().await;
    r.activity(ActivityFilter::All, 3).await;
    let gate = Arc::new(Semaphore::new(0));
    *r.s.feed_gate.lock().unwrap() = Some(gate.clone());
    new_mention(&r, 1);
    r.gw.send(live(&live_ts(1), "hey <@U0>")).unwrap();
    // The reload has its page, with KEY_M still unread, when the mark is made.
    r.s.feed_entered.notified().await;
    *r.s.feed_gate.lock().unwrap() = None;
    r.send(Command::ActivityMarkRead {
        key: KEY_M.into(),
        read: true,
    });
    r.until(|v| unread_of(v, KEY_M) == Some(false)).await;
    gate.add_permits(1);
    let v = r
        .until(|v| list(v).is_some_and(|l| l.items.len() == 4))
        .await;
    assert_eq!(unread_of(&v, KEY_M), Some(false));
    assert_eq!(v.activity_unread, 2);
}

#[tokio::test(start_paused = true)]
async fn badge_refresh_keeps_bodies_when_messages_list_fails() {
    let r = start().await;
    r.activity(ActivityFilter::All, 3).await;
    r.s.fail_list.store(true, Ordering::SeqCst);
    let key = new_mention(&r, 1);
    r.gw.send(live(&live_ts(1), "hey <@U0>")).unwrap();
    let v = r
        .until(|v| list(v).is_some_and(|l| l.items.len() == 4))
        .await;
    for i in &list(&v).unwrap().items {
        assert_eq!(i.message.is_some(), i.key != key, "{}", i.key);
    }
}

#[tokio::test(start_paused = true)]
async fn failed_activity_load_recovers_at_live_trigger() {
    let s = Shared::default();
    s.fail_feed.store(true, Ordering::SeqCst);
    let r = start_with(s).await;
    r.send(Command::OpenView(ViewKind::Activity(ActivityFilter::All)));
    r.until(|v| {
        v.side
            .as_ref()
            .is_some_and(|d| matches!(d.state, ViewStatus::Error(_)))
    })
    .await;
    r.s.fail_feed.store(false, Ordering::SeqCst);
    new_mention(&r, 1);
    r.gw.send(live(&live_ts(1), "hey <@U0>")).unwrap();
    let v = r
        .until(|v| v.side.as_ref().unwrap().state == ViewStatus::Ready)
        .await;
    let l = list(&v).unwrap();
    assert_eq!(l.items.len(), 4);
    // Page 1 came from the reload: its cursor pages on.
    assert!(l.has_more);
    assert_eq!(v.activity_unread, 3);
}

#[tokio::test(start_paused = true)]
async fn others_reaction_to_own_message_refreshes_activity() {
    let r = start().await;
    r.until(|v| v.activity_unread == 2).await;
    r.send(Command::OpenChannel("C1".into()));
    r.until(|v| v.selected.as_deref() == Some("C1") && v.messages.len() == 2)
        .await;
    let react = |user: &str| {
        GatewayEvent::Event(Event::ReactionAdded {
            channel: "C1".into(),
            ts: T1.into(),
            name: "tada".into(),
            user: user.into(),
        })
    };
    let before = feed_calls(&r);
    r.gw.send(react(ME)).unwrap();
    tokio::time::sleep(Duration::from_secs(30)).await;
    assert_eq!(feed_calls(&r), before);
    r.gw.send(react("U2")).unwrap();
    tokio::time::sleep(Duration::from_secs(30)).await;
    assert_eq!(feed_calls(&r), before + 1);
}

#[tokio::test(start_paused = true)]
async fn thread_marked_event_refreshes_activity() {
    let r = start().await;
    r.until(|v| v.activity_unread == 2).await;
    let before = feed_calls(&r);
    r.gw.send(GatewayEvent::Event(Event::ThreadMarked {
        channel: "C1".into(),
        thread_ts: R1.into(),
        last_read: Some(T2.into()),
    }))
    .unwrap();
    tokio::time::sleep(Duration::from_secs(30)).await;
    assert_eq!(feed_calls(&r), before + 1);
}
