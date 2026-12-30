//! Channel browser (D14), join, leave, create (D18) and new message (D13): a fake source and a
//! channel-fed gateway; paused tokio time, no network.

use slack_api::{
    AuthTest, ChannelInfo, ChannelsPage, Conversation, ConversationCounts,
    ConversationKind as ConvKind, Counts, Event, GatewayEvent, HistoryPage, Message, Team,
    ThreadCounts, User, UserBoot,
};
use slack_core::*;
use slack_store::{Store, UserRecord, WorkspaceRecord};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::Notify;
use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};

#[path = "channels/browse.rs"]
mod browse;
#[path = "channels/cleanup.rs"]
mod cleanup;

const ME: &str = "U0";
const NAME_TAKEN: &str = "That name is already taken by a channel, username, or user group.";

/// (id, handle, real name, display name, bot, deleted)
const PEOPLE: [(&str, &str, &str, &str, bool, bool); 6] = [
    (ME, "me", "Hope Me", "", false, false),
    ("U1", "ada", "Ada Lovelace", "ada", false, false),
    ("U2", "grace", "Grace Hopper", "", false, false),
    ("U3", "hopkins", "Johns Hopkins", "Hop", false, false),
    ("U4", "hopbot", "Hop Bot", "", true, false),
    ("U5", "hopeless", "Hope Less", "", false, true),
];

fn record(id: &str) -> UserRecord {
    let p = PEOPLE.iter().find(|p| p.0 == id).expect("known user");
    UserRecord {
        id: p.0.into(),
        name: p.1.into(),
        real_name: p.2.into(),
        display_name: p.3.into(),
        avatar_url: None,
        is_bot: p.4,
        deleted: p.5,
        ..Default::default()
    }
}

fn user(id: &str) -> User {
    let r = record(id);
    let some = |s: String| Some(s).filter(|s| !s.is_empty());
    User {
        id: r.id,
        name: r.name,
        real_name: some(r.real_name),
        display_name: some(r.display_name),
        is_bot: r.is_bot,
        deleted: r.deleted,
        avatar_url: None,
        ..Default::default()
    }
}

fn conv(id: &str, name: &str, kind: ConvKind, user: Option<&str>) -> Conversation {
    Conversation {
        id: id.into(),
        name: name.into(),
        kind,
        is_private: kind != ConvKind::Channel,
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

fn info(id: &str, name: &str, topic: Option<&str>, members: Option<u32>) -> ChannelInfo {
    ChannelInfo {
        id: id.into(),
        name: name.into(),
        is_private: false,
        is_archived: false,
        is_member: false,
        num_members: members,
        topic: topic.map(Into::into),
        purpose: None,
        created: None,
    }
}

#[derive(Default)]
struct Shared {
    /// The conversations boot lists.
    convs: Mutex<Vec<Conversation>>,
    /// `conversations.list` pages; `None` is a failing page.
    pages: Mutex<Vec<Option<ChannelsPage>>>,
    /// Holds the page after this many until notified.
    held_page: Mutex<Option<(usize, Arc<Notify>)>>,
    list_calls: Mutex<Vec<Option<String>>>,
    /// Whether each of those asked for the archived channels too.
    listed_archived: Mutex<Vec<bool>>,
    joins: Mutex<Vec<String>>,
    leaves: Mutex<Vec<String>>,
    fail_leave: AtomicBool,
    /// Channels besides #general, #random and the DM.
    extra: Vec<&'static str>,
    /// Slack refuses to leave this one.
    refused_leave: Option<&'static str>,
    /// This many leaves are rate limited first.
    limited_leaves: AtomicUsize,
    mutes: cleanup::Mutes,
    creates: Mutex<Vec<(String, bool)>>,
    opens: Mutex<Vec<Vec<String>>>,
    /// (channel, text) of each `chat.postMessage`.
    posts: Mutex<Vec<(String, String)>>,
}

struct Fake {
    s: Arc<Shared>,
    realtime: Mutex<Option<Realtime>>,
}

fn slack(code: &str) -> slack_api::Error {
    slack_api::Error::Slack { code: code.into() }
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
        let convs = self.s.convs.lock().unwrap().clone();
        let of = |k: ConvKind| convs.iter().filter(|c| c.kind == k).cloned().collect();
        Ok(UserBoot {
            self_user: user(ME),
            team: Team {
                id: "T1".into(),
                name: "Acme".into(),
                domain: None,
                url: None,
                icon: None,
            },
            channels: of(ConvKind::Channel),
            ims: of(ConvKind::Im),
            mpims: of(ConvKind::Mpim),
            is_open: convs
                .iter()
                .filter(|c| c.kind != ConvKind::Channel)
                .map(|c| c.id.clone())
                .collect(),
            muted: Default::default(),
            channel_sort: None,
            sidebar_behavior: None,
            enterprise_id: None,
            notify_prefs: Default::default(),
        })
    }
    async fn counts(&self) -> slack_api::Result<Counts> {
        let count = |c: &Conversation| ConversationCounts {
            id: c.id.clone(),
            has_unreads: false,
            mention_count: 0,
            latest: None,
            last_read: None,
        };
        let convs = self.s.convs.lock().unwrap();
        let of = |k: ConvKind| convs.iter().filter(|c| c.kind == k).map(count).collect();
        Ok(Counts {
            channels: of(ConvKind::Channel),
            mpims: of(ConvKind::Mpim),
            ims: of(ConvKind::Im),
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
            messages: vec![],
            has_more: false,
            next_cursor: None,
        })
    }
    async fn user_info(&self, id: &str) -> slack_api::Result<User> {
        Ok(user(id))
    }
    async fn history_range(
        &self,
        c: &str,
        _: Option<&str>,
        _: Option<&str>,
        _: bool,
        _: u32,
    ) -> slack_api::Result<HistoryPage> {
        self.conversation_history(c, 0, None).await
    }
    async fn replies(
        &self,
        c: &str,
        _: &str,
        _: u32,
        _: Option<&str>,
    ) -> slack_api::Result<HistoryPage> {
        self.conversation_history(c, 0, None).await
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
        Err(slack("no"))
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
    async fn conversations_list(
        &self,
        cursor: Option<&str>,
        limit: u32,
        listing: slack_api::ChannelListing,
    ) -> slack_api::Result<ChannelsPage> {
        assert!(listing.private, "your private channels are listed");
        self.s
            .listed_archived
            .lock()
            .unwrap()
            .push(listing.archived);
        assert_eq!(limit, 200);
        let at = {
            let mut calls = self.s.list_calls.lock().unwrap();
            calls.push(cursor.map(Into::into));
            calls.len() - 1
        };
        let held = self.s.held_page.lock().unwrap().clone();
        if let Some((_, release)) = held.filter(|h| h.0 == at) {
            release.notified().await;
        }
        let page = self.s.pages.lock().unwrap().get(at).cloned();
        page.flatten().ok_or_else(|| slack("ratelimited"))
    }
    async fn conversation_info(
        &self,
        channel: &str,
    ) -> slack_api::Result<slack_api::ConversationInfo> {
        let note = || slack_api::ConversationNote {
            value: String::new(),
            creator: None,
            last_set: None,
        };
        Ok(slack_api::ConversationInfo {
            id: channel.into(),
            name: "linked".into(),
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
            num_members: Some(2),
        })
    }
    async fn join(&self, channel: &str) -> slack_api::Result<ChannelInfo> {
        self.s.joins.lock().unwrap().push(channel.into());
        let name = format!("joined-{}", channel.to_lowercase());
        self.s
            .convs
            .lock()
            .unwrap()
            .push(conv(channel, &name, ConvKind::Channel, None));
        Ok(ChannelInfo {
            is_member: true,
            ..info(channel, &name, None, Some(3))
        })
    }
    async fn leave(&self, channel: &str) -> slack_api::Result<()> {
        self.s.leaves.lock().unwrap().push(channel.into());
        let limited = self.s.limited_leaves.load(Ordering::SeqCst);
        if limited > 0 {
            self.s.limited_leaves.store(limited - 1, Ordering::SeqCst);
            let retry_after = Duration::from_secs(5);
            return Err(slack_api::Error::RateLimited { retry_after });
        }
        if self.s.fail_leave.load(Ordering::SeqCst) || self.s.refused_leave == Some(channel) {
            return Err(slack("internal_error"));
        }
        self.s.convs.lock().unwrap().retain(|c| c.id != channel);
        Ok(())
    }
    async fn prefs_set_notification(
        &self,
        _: &str,
        value: &str,
        target: &slack_api::NotifyTarget,
        _: bool,
    ) -> slack_api::Result<()> {
        self.s.mutes.take(value, target)
    }
    async fn create_channel(&self, name: &str, private: bool) -> slack_api::Result<ChannelInfo> {
        self.s.creates.lock().unwrap().push((name.into(), private));
        if name == "taken" {
            return Err(slack("name_taken"));
        }
        self.s
            .convs
            .lock()
            .unwrap()
            .push(conv("CNEW", name, ConvKind::Channel, None));
        Ok(ChannelInfo {
            is_private: private,
            is_member: true,
            ..info("CNEW", name, None, Some(1))
        })
    }
    async fn open_conversation(&self, users: &[String]) -> slack_api::Result<String> {
        self.s.opens.lock().unwrap().push(users.to_vec());
        // A group DM: boot lists it from now on, with you among its members.
        let mut mpim = conv("G1", "mpdm-ada--grace-1", ConvKind::Mpim, None);
        mpim.members = users.iter().cloned().chain([ME.to_string()]).collect();
        self.s.convs.lock().unwrap().push(mpim);
        Ok("G1".into())
    }
    fn realtime(&self, _: &str) -> Option<Realtime> {
        self.realtime.lock().unwrap().take()
    }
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

    async fn open(&self, id: &str) {
        self.send(Command::OpenChannel(id.into()));
        self.until(|v| v.selected.as_deref() == Some(id)).await;
    }

    async fn browse(&self, query: &str) -> Arc<ViewState> {
        self.send(Command::BrowseChannels {
            query: query.into(),
        });
        self.until(|v| {
            v.browser
                .as_ref()
                .is_some_and(|b| b.query == query && !b.loading)
        })
        .await
    }
}

fn rows(v: &ViewState) -> Vec<String> {
    v.sections
        .iter()
        .flat_map(|s| &s.rows)
        .map(|r| r.id.clone())
        .collect()
}

fn people(v: &ViewState) -> Vec<&str> {
    v.people.iter().map(|p| p.id.as_str()).collect()
}

async fn start_with(s: Shared) -> Run {
    *s.convs.lock().unwrap() = vec![
        conv("C1", "general", ConvKind::Channel, None),
        conv("C2", "random", ConvKind::Channel, None),
        conv("D1", "", ConvKind::Im, Some("U1")),
    ];
    let extra = s.extra.iter();
    let extra: Vec<_> = extra
        .map(|id| conv(id, &id.to_lowercase(), ConvKind::Channel, None))
        .collect();
    s.convs.lock().unwrap().extend(extra);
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
    let cached: Vec<UserRecord> = PEOPLE.iter().map(|p| record(p.0)).collect();
    store.put_users(&cached).unwrap();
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
    start_with(Shared::default()).await
}

/// The team's public channels in one page.
fn one_page() -> Shared {
    let s = Shared::default();
    *s.pages.lock().unwrap() = vec![Some(ChannelsPage {
        channels: vec![
            info("C9", "zeta", Some("Design reviews on Fridays"), Some(12)),
            info("C1", "general", None, Some(40)),
            info("C5", "design-team", Some("Pixels"), Some(1)),
            info("C2", "random", None, None),
            info("C6", "brand-design", None, Some(7)),
        ],
        next_cursor: None,
    })];
    s
}

#[tokio::test(start_paused = true)]
async fn search_marks_a_channel_list_known_in_part() {
    let s = Shared::default();
    *s.pages.lock().unwrap() = vec![
        Some(ChannelsPage {
            channels: vec![info("C7", "ops", None, None)],
            next_cursor: Some("p2".into()),
        }),
        None,
    ];
    let r = start_with(s).await;
    r.send(Command::Search {
        query: "nothing-matches".into(),
        tab: SearchTab::Channels,
        page: 1,
    });
    let done = |v: &ViewState| {
        let tabs = v.search.as_ref().map(|s| &s.tabs);
        tabs.is_some_and(|t| t.channels.state.status == SearchStatus::Done)
    };
    let v = r.until(done).await;
    let state = &v.search.as_ref().unwrap().tabs.channels.state;
    assert!(state.partial);
    assert_eq!(state.total, None);
}

#[tokio::test(start_paused = true)]
async fn browse_first_page_failure_is_an_error() {
    let r = start().await;
    let v = r.browse("").await;
    let b = v.browser.as_ref().unwrap();
    assert!(b.rows.is_empty());
    assert_eq!(
        b.error.as_deref(),
        Some("Slack is busy. Try again in a minute.")
    );
}

#[tokio::test(start_paused = true)]
async fn join_adds_row_and_opens() {
    let r = start_with(one_page()).await;
    r.browse("design").await;
    r.send(Command::Join {
        channel: "C5".into(),
    });
    let v = r
        .until(|v| v.selected.as_deref() == Some("C5") && rows(v).contains(&"C5".to_string()))
        .await;
    assert!(v.browser.is_none());
    assert_eq!(*r.s.joins.lock().unwrap(), ["C5"]);
    // Marked joined in the browser from now on, by the name the join answered with.
    let v = r.browse("joined-c5").await;
    let b = v.browser.as_ref().unwrap();
    assert!(b.rows.iter().any(|r| r.id == "C5" && r.joined));
}

#[tokio::test(start_paused = true)]
async fn join_then_joined_event_is_idempotent() {
    let r = start().await;
    r.send(Command::Join {
        channel: "C5".into(),
    });
    r.until(|v| v.selected.as_deref() == Some("C5")).await;
    r.gw.send(GatewayEvent::Event(Event::Joined {
        conversation: conv("C5", "joined-c5", ConvKind::Channel, None),
    }))
    .unwrap();
    r.settle().await;
    let v = r.core.view();
    assert_eq!(rows(&v).iter().filter(|id| *id == "C5").count(), 1);
    assert_eq!(v.selected.as_deref(), Some("C5"));
    // Joining a channel already in the sidebar only opens it.
    r.open("C1").await;
    r.send(Command::Join {
        channel: "C5".into(),
    });
    r.until(|v| v.selected.as_deref() == Some("C5")).await;
    assert_eq!(*r.s.joins.lock().unwrap(), ["C5"]);
}

#[tokio::test(start_paused = true)]
async fn joining_elsewhere_ends_the_join_bar() {
    let r = start().await;
    r.send(Command::OpenLinked {
        channel: "C5".into(),
        ts: None,
        thread_ts: None,
    });
    r.until(|v| v.composer_bar.is_some()).await;
    r.gw.send(GatewayEvent::Event(Event::Joined {
        conversation: conv("C5", "linked", ConvKind::Channel, None),
    }))
    .unwrap();
    let v = r.until(|v| v.composer_bar.is_none()).await;
    assert_eq!(v.selected.as_deref(), Some("C5"));
}

#[tokio::test(start_paused = true)]
async fn leave_removes_row_selects_next() {
    let r = start().await;
    r.open("C1").await;
    assert!(r.core.view().has_conversation("C1"));
    r.send(Command::Leave {
        channel: "C1".into(),
    });
    let v = r
        .until(|v| !rows(v).contains(&"C1".to_string()) && v.selected.as_deref() == Some("C2"))
        .await;
    assert!(v.toast.is_none());
    assert!(!v.has_conversation("C1") && v.has_conversation("C2"));
    r.settle().await;
    assert_eq!(*r.s.leaves.lock().unwrap(), ["C1"]);
    // The realtime echo changes nothing more.
    r.gw.send(GatewayEvent::Event(Event::Left {
        channel: "C1".into(),
    }))
    .unwrap();
    r.settle().await;
    let v = r.core.view();
    assert_eq!(v.selected.as_deref(), Some("C2"));
    assert!(!rows(&v).contains(&"C1".to_string()));
}

#[tokio::test(start_paused = true)]
async fn leave_failure_restores() {
    let s = Shared::default();
    s.fail_leave.store(true, Ordering::SeqCst);
    let r = start_with(s).await;
    let before = rows(&r.core.view());
    r.send(Command::Leave {
        channel: "C2".into(),
    });
    let v = r.until(|v| v.toast.is_some()).await;
    assert_eq!(
        v.toast.as_ref().unwrap().text,
        "Couldn't leave #random. Slack had a problem. Please try again."
    );
    assert_eq!(rows(&v), before);
}

#[tokio::test(start_paused = true)]
async fn create_channel_opens_it() {
    let r = start().await;
    r.send(Command::CreateChannel {
        name: "Launch  Plan!".into(),
        private: true,
    });
    let v = r.until(|v| v.selected.as_deref() == Some("CNEW")).await;
    assert_eq!(
        *r.s.creates.lock().unwrap(),
        [("launch-plan".to_string(), true)]
    );
    assert!(rows(&v).contains(&"CNEW".to_string()));
    assert_eq!(v.channel_title, "#launch-plan");
    assert_eq!(v.create_channel, None);
}

#[tokio::test(start_paused = true)]
async fn create_name_taken_is_error_data() {
    let r = start().await;
    r.send(Command::CreateChannel {
        name: "Taken".into(),
        private: false,
    });
    let v = r
        .until(|v| v.create_channel.as_ref().is_some_and(|c| !c.busy))
        .await;
    let state = v.create_channel.clone().unwrap();
    assert_eq!(state.error.as_deref(), Some(NAME_TAKEN));
    assert!(!rows(&v).contains(&"CNEW".to_string()));
    // An empty name is refused before Slack is asked.
    r.send(Command::CreateChannel {
        name: " ## ".into(),
        private: false,
    });
    let v = r
        .until(|v| {
            v.create_channel.as_ref().and_then(|c| c.error.as_deref())
                == Some(NameError::Empty.message())
        })
        .await;
    assert!(!v.create_channel.as_ref().unwrap().busy);
    assert_eq!(r.s.creates.lock().unwrap().len(), 1);
    r.send(Command::CloseCreateChannel);
    r.until(|v| v.create_channel.is_none()).await;
}

#[tokio::test(start_paused = true)]
async fn open_dm_single_known_user_reuses_im() {
    let r = start().await;
    r.send(Command::OpenDm {
        users: vec!["U1".into()],
    });
    r.until(|v| v.selected.as_deref() == Some("D1")).await;
    assert!(r.s.opens.lock().unwrap().is_empty());
}

#[tokio::test(start_paused = true)]
async fn open_dm_with_two_users_is_mpim() {
    let r = start().await;
    r.send(Command::OpenDm {
        users: vec!["U1".into(), "U2".into()],
    });
    let v = r.until(|v| v.selected.as_deref() == Some("G1")).await;
    assert_eq!(
        *r.s.opens.lock().unwrap(),
        [vec!["U1".to_string(), "U2".to_string()]]
    );
    let row = v
        .sections
        .iter()
        .flat_map(|s| &s.rows)
        .find(|r| r.id == "G1")
        .expect("group DM row");
    assert_eq!(row.kind, ChannelKind::Mpim);
    // Asked again: the shown group DM opens without Slack.
    r.open("C1").await;
    r.send(Command::OpenDm {
        users: vec!["U2".into(), "U1".into()],
    });
    r.until(|v| v.selected.as_deref() == Some("G1")).await;
    assert_eq!(r.s.opens.lock().unwrap().len(), 1);
}

#[tokio::test(start_paused = true)]
async fn open_dm_and_send_sends_after_open() {
    let r = start().await;
    r.send(Command::OpenDmAndSend {
        users: vec!["U1".into(), "U2".into()],
        text: "hello both".into(),
    });
    r.until(|v| v.selected.as_deref() == Some("G1")).await;
    r.settle().await;
    assert_eq!(
        *r.s.posts.lock().unwrap(),
        [("G1".to_string(), "hello both".to_string())]
    );
    // A blank text only opens; a shown DM gets the text at once.
    r.open("C1").await;
    r.send(Command::OpenDmAndSend {
        users: vec!["U1".into()],
        text: "  ".into(),
    });
    r.until(|v| v.selected.as_deref() == Some("D1")).await;
    r.send(Command::OpenDmAndSend {
        users: vec!["U1".into()],
        text: "hi".into(),
    });
    r.settle().await;
    assert_eq!(
        r.s.posts.lock().unwrap().last().cloned(),
        Some(("D1".to_string(), "hi".to_string()))
    );
    assert_eq!(r.s.posts.lock().unwrap().len(), 2);
}

#[tokio::test(start_paused = true)]
async fn people_search_matches_display_and_real_name() {
    let r = start().await;
    r.send(Command::PeopleSearch {
        query: "hop".into(),
    });
    // A name starting with the query (display "Hop") before a later word ("Grace Hopper");
    // you are not listed.
    let v = r.until(|v| !v.people.is_empty()).await;
    assert_eq!(people(&v), ["U3", "U2"]);
    assert_eq!(v.people[0].name, "Hop");
    assert_eq!(v.people[0].second_name, "Johns Hopkins");
    assert_eq!(v.people[1].name, "Grace Hopper");
    r.send(Command::PeopleSearch {
        query: "LOVELACE".into(),
    });
    let v = r.until(|v| people(v) == ["U1"]).await;
    assert_eq!(v.people[0].name, "ada");
    r.send(Command::PeopleSearch { query: " ".into() });
    r.until(|v| v.people.is_empty()).await;
}

#[tokio::test(start_paused = true)]
async fn people_search_excludes_bots_and_deleted() {
    let r = start().await;
    r.send(Command::PeopleSearch {
        query: "hope".into(),
    });
    r.settle().await;
    // "Hope Less" is deleted, "Hope Me" is you.
    assert!(r.core.view().people.is_empty());
    r.send(Command::PeopleSearch {
        query: "bot".into(),
    });
    r.settle().await;
    assert!(r.core.view().people.is_empty());
    r.send(Command::PeopleSearch { query: "h".into() });
    let v = r.until(|v| !v.people.is_empty()).await;
    assert_eq!(people(&v), ["U3", "U2"]);
}
