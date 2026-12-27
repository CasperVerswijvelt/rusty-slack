//! What the app asks Slack, counted per method: a cold and a warm start, opening a channel once
//! and again, and a reconnect, on a workspace with a thousand unread DMs. A number that goes up
//! here is a call every user makes.

use crate::realtime_support::*;
use slack_api::{
    ActivityPage, Bookmark, ConversationInfo, DndInfo, Gif, PinnedItem, SavedFilter, SavedPage,
    ScheduledMessage, SectionsPage, SlashCommand, StarsPage, ThreadsView, UserGroup,
};
use slack_store::UserRecord;
use std::collections::BTreeMap;

const DMS: usize = 1000;
const AUTHORS: usize = 10;

type Calls = Arc<Mutex<BTreeMap<&'static str, usize>>>;
type Refusals = Arc<Mutex<HashMap<String, Vec<slack_api::Error>>>>;

/// Answers every read, and counts them.
struct Counting {
    boot: UserBoot,
    counts: Counts,
    calls: Calls,
    asked: Arc<Mutex<Vec<String>>>,
    /// What `users.info` answers for these ids instead, one each.
    refuse: Refusals,
    realtime: Mutex<Option<Realtime>>,
}

impl Counting {
    /// One round trip.
    async fn call<T>(&self, method: &'static str, answer: T) -> slack_api::Result<T> {
        *self.calls.lock().unwrap().entry(method).or_default() += 1;
        tokio::time::sleep(Duration::from_millis(100)).await;
        Ok(answer)
    }
}

impl AppSource for Counting {
    async fn app_commands(&self) -> slack_api::Result<Vec<SlashCommand>> {
        self.call("client.appCommands", Vec::new()).await
    }
}
impl slack_core::ChannelAdminSource for Counting {}
impl PeopleSource for Counting {}

impl SlackSource for Counting {
    async fn auth_test(&self) -> slack_api::Result<AuthTest> {
        let answer = AuthTest {
            user_id: ME.into(),
            team_id: "T1".into(),
            team: "Acme".into(),
            url: "https://acme.slack.com/".parse().unwrap(),
            user: Some("me".into()),
        };
        self.call("auth.test", answer).await
    }
    async fn user_boot(&self) -> slack_api::Result<UserBoot> {
        self.call("client.userBoot", self.boot.clone()).await
    }
    async fn counts(&self) -> slack_api::Result<Counts> {
        let refused = self
            .refuse
            .lock()
            .unwrap()
            .get_mut("counts")
            .and_then(Vec::pop);
        if let Some(e) = refused {
            return Err(e);
        }
        self.call("client.counts", self.counts.clone()).await
    }
    async fn conversation_history(
        &self,
        _: &str,
        _: u32,
        _: Option<&str>,
    ) -> slack_api::Result<HistoryPage> {
        let messages = (0..AUTHORS).rev().map(|n| {
            let ts = format!("17000001{n:02}.000100");
            msg(&ts, &format!("UA{n}"), "hello")
        });
        let page = HistoryPage {
            messages: messages.collect(),
            ..empty_page()
        };
        self.call("conversations.history", page).await
    }
    async fn user_info(&self, user: &str) -> slack_api::Result<User> {
        self.asked.lock().unwrap().push(user.into());
        let known = user_of(user, &format!("Peer {user}"));
        self.call("users.info", known.clone()).await?;
        let mut refuse = self.refuse.lock().unwrap();
        match refuse.get_mut(user).and_then(Vec::pop) {
            Some(e) => Err(e),
            None => Ok(known),
        }
    }
    async fn history_range(
        &self,
        _: &str,
        _: Option<&str>,
        _: Option<&str>,
        _: bool,
        _: u32,
    ) -> slack_api::Result<HistoryPage> {
        self.call("conversations.history (range)", empty_page())
            .await
    }
    async fn replies(
        &self,
        _: &str,
        _: &str,
        _: u32,
        _: Option<&str>,
    ) -> slack_api::Result<HistoryPage> {
        self.call("conversations.replies", empty_page()).await
    }
    async fn post_message(
        &self,
        _: &str,
        _: &str,
        _: Option<&str>,
        _: bool,
    ) -> slack_api::Result<Message> {
        self.call("chat.postMessage", Message::default()).await
    }
    async fn update_message(&self, _: &str, _: &str, _: &str) -> slack_api::Result<()> {
        self.call("chat.update", ()).await
    }
    async fn delete_message(&self, _: &str, _: &str) -> slack_api::Result<()> {
        self.call("chat.delete", ()).await
    }
    async fn search(&self, _: &str, _: u32) -> slack_api::Result<slack_api::SearchPage> {
        self.call("search.messages", ()).await?;
        Err(slack_api::Error::Unsupported)
    }
    async fn mark(&self, _: &str, _: &str) -> slack_api::Result<()> {
        self.call("conversations.mark", ()).await
    }
    async fn add_reaction(&self, _: &str, _: &str, _: &str) -> slack_api::Result<()> {
        self.call("reactions.add", ()).await
    }
    async fn remove_reaction(&self, _: &str, _: &str, _: &str) -> slack_api::Result<()> {
        self.call("reactions.remove", ()).await
    }
    async fn emoji_list(&self) -> slack_api::Result<slack_api::EmojiList> {
        self.call("emoji.list", Default::default()).await
    }
    async fn channel_sections(&self, _: Option<&str>) -> slack_api::Result<SectionsPage> {
        self.call("users.channelSections.list", Default::default())
            .await
    }
    async fn starred_page(&self, _: u32) -> slack_api::Result<StarsPage> {
        self.call("stars.list", Default::default()).await
    }
    async fn threads_view(&self, _: Option<&str>, _: u32) -> slack_api::Result<ThreadsView> {
        self.call("subscriptions.thread.getView", Default::default())
            .await
    }
    async fn activity_feed(
        &self,
        _: &[&str],
        _: Option<&str>,
        _: u32,
    ) -> slack_api::Result<ActivityPage> {
        self.call("activity.feed", Default::default()).await
    }
    async fn saved_list(&self, _: SavedFilter, _: Option<&str>) -> slack_api::Result<SavedPage> {
        self.call("saved.list", Default::default()).await
    }
    async fn users_prefs_get(
        &self,
        _: &[&str],
    ) -> slack_api::Result<serde_json::Map<String, serde_json::Value>> {
        self.call("users.prefs.get", Default::default()).await
    }
    async fn pins_list(&self, _: &str) -> slack_api::Result<Vec<PinnedItem>> {
        self.call("pins.list", Vec::new()).await
    }
    async fn bookmarks_list(&self, _: &str) -> slack_api::Result<Vec<Bookmark>> {
        self.call("bookmarks.list", Vec::new()).await
    }
    async fn chat_scheduled_list(
        &self,
        _: Option<&str>,
    ) -> slack_api::Result<(Vec<ScheduledMessage>, Option<String>)> {
        self.call("chat.scheduledMessages.list", Default::default())
            .await
    }
    async fn gifs(&self, _: &str) -> slack_api::Result<Vec<Gif>> {
        self.call("gif.search", Vec::new()).await
    }
    async fn gif_picker_allowed(&self, _: &str, _: bool) -> slack_api::Result<bool> {
        self.call("client.extras", true).await
    }
    async fn conversation_info(&self, channel: &str) -> slack_api::Result<ConversationInfo> {
        let info = ConversationInfo {
            id: channel.into(),
            name: "general".into(),
            is_member: Some(true),
            ..Default::default()
        };
        self.call("conversations.info", info).await
    }
    async fn users_get_presence(&self) -> slack_api::Result<OwnPresence> {
        self.call("users.getPresence", ()).await?;
        Err(slack_api::Error::Unsupported)
    }
    async fn dnd_info(&self) -> slack_api::Result<DndInfo> {
        self.call("dnd.info", Default::default()).await
    }
    async fn dnd_info_of(&self, _: &str) -> slack_api::Result<DndInfo> {
        self.call("dnd.info", Default::default()).await
    }
    async fn usergroups_list(&self, _: bool) -> slack_api::Result<Vec<UserGroup>> {
        self.call("usergroups.list", Vec::new()).await
    }
    fn realtime(&self, _: &str) -> Option<Realtime> {
        self.realtime.lock().unwrap().take()
    }
}

/// Runs the app over [`Counting`]; `calls` gives what was asked since the last look.
struct Census {
    run: Run,
    calls: Calls,
    asked: Arc<Mutex<Vec<String>>>,
    refuse: Refusals,
}

impl Census {
    async fn start(store: Store, dms: usize) -> Self {
        let (fake, gw) = fake();
        let mut boot = fake.boot.lock().unwrap().clone();
        let mut all = vec![("C1".to_string(), A.to_string())];
        boot.channels.truncate(1);
        (boot.mpims, boot.ims, boot.is_open) = (vec![], vec![], vec![]);
        for n in 0..dms {
            let id = format!("D{n}");
            let dm = api_conv(&id, "", ApiKind::Im, Some(&format!("U{}", n + 1)));
            boot.ims.push(dm);
            boot.is_open.push(id.clone());
            all.push((id, format!("{}.000100", 1_700_000_000 + n)));
        }
        let all: Vec<_> = all
            .iter()
            .map(|(id, ts)| (id.as_str(), id != "C1", 0, ts.as_str(), "0"))
            .collect();
        let source = Counting {
            boot,
            counts: counts(&all),
            calls: Arc::default(),
            asked: Arc::default(),
            refuse: Arc::default(),
            realtime: Mutex::new(fake.realtime.lock().unwrap().take()),
        };
        let (calls, asked) = (source.calls.clone(), source.asked.clone());
        let refuse = source.refuse.clone();
        let n = Arc::new(Notify::new());
        let notify = n.clone();
        let core = Core::start_in_runtime(
            store,
            source,
            chrono_tz::Europe::Brussels,
            MediaOptions::default(),
            move || notify.notify_one(),
        );
        let run = Run { core, n, gw };
        Self {
            run,
            calls,
            asked,
            refuse,
        }
    }

    async fn after(&self, secs: u64) -> Vec<String> {
        tokio::time::sleep(Duration::from_secs(secs)).await;
        let calls = std::mem::take(&mut *self.calls.lock().unwrap());
        calls.iter().map(|(m, n)| format!("{n} {m}")).collect()
    }

    fn asked(&self, id: &str) -> usize {
        self.asked
            .lock()
            .unwrap()
            .iter()
            .filter(|u| *u == id)
            .count()
    }
}

fn person(id: String) -> UserRecord {
    UserRecord {
        name: id.to_lowercase(),
        display_name: format!("Peer {id}"),
        avatar_url: Some("https://example.test/a.png".into()),
        id,
        ..UserRecord::default()
    }
}

/// (when, its calls). Lookups are paced: 10 at once for the sidebar, then 80 a minute.
type Case = (&'static str, &'static [&'static str]);

/// The first second of a start.
const START: Case = (
    "start",
    &[
        "1 activity.feed",
        "1 auth.test",
        "1 client.appCommands",
        "1 client.counts",
        "1 client.extras",
        "1 client.userBoot",
        "1 dnd.info",
        "1 emoji.list",
        "1 saved.list",
        "1 stars.list",
        "1 subscriptions.thread.getView",
        "1 usergroups.list",
        "1 users.channelSections.list",
        "11 users.info",
        "1 users.prefs.get",
    ],
);
/// The first minute of the live connection. The counts are read again: what came between the
/// start's read and the connection is in no event.
const CONNECT: Case = (
    "connect",
    &["1 client.counts", "1 users.getPresence", "80 users.info"],
);
/// Later opens read the history again: it also finds what no event told.
const OPENS: [Case; 4] = [
    (
        "first open",
        &[
            "1 bookmarks.list",
            "1 conversations.history",
            "1 conversations.info",
            "1 pins.list",
            "10 users.info",
        ],
    ),
    (
        "first open of a DM",
        &[
            "1 bookmarks.list",
            "1 conversations.history",
            "1 dnd.info",
            "1 pins.list",
        ],
    ),
    ("second open", &["1 conversations.history"]),
    (
        "second open of a DM",
        &["1 conversations.history", "1 dnd.info"],
    ),
];
/// A gap hides changes: the lists again, and a pause of yours or of the open DM's person.
const RECONNECT: Case = (
    "reconnect",
    &[
        "1 client.counts",
        "1 conversations.history",
        "2 dnd.info",
        "1 emoji.list",
        "1 saved.list",
        "1 stars.list",
        "1 users.getPresence",
    ],
);
/// More than ten minutes away: a full sync instead of the counts, and nothing twice.
const LONG_GAP: Case = (
    "reconnect after a long gap",
    &[
        "1 auth.test",
        "1 client.appCommands",
        "1 client.counts",
        "1 client.extras",
        "1 client.userBoot",
        "1 conversations.history",
        "2 dnd.info",
        "1 emoji.list",
        "1 saved.list",
        "1 stars.list",
        "1 usergroups.list",
        "1 users.channelSections.list",
        "1 users.getPresence",
        "1 users.prefs.get",
    ],
);
/// The rest of the names: everyone unknown, but only the latest hundred of the known.
const COLD_REST: Case = ("rest, cold", &["909 users.info"]);
const WARM_REST: Case = ("rest, warm", &["9 users.info"]);

#[tokio::test(start_paused = true)]
async fn calls_per_case() {
    for warm in [false, true] {
        let store = store_with_workspace();
        if warm {
            let peers = (0..=DMS).map(|n| person(format!("U{n}")));
            store.put_users(&peers.collect::<Vec<_>>()).unwrap();
        }
        let started = tokio::time::Instant::now();
        let c = Census::start(store, DMS).await;
        c.run.until(|v| v.status == Status::Ready).await;
        // On the paused clock.
        assert!(
            started.elapsed() < Duration::from_secs(1),
            "names waited for"
        );
        let check = async |case: Case, secs| {
            assert_eq!(c.after(secs).await, case.1, "{}, warm: {warm}", case.0);
        };
        check(START, 1).await;
        c.run.gateway(GatewayEvent::Connected);
        check(CONNECT, 60).await;
        check(if warm { WARM_REST } else { COLD_REST }, 1800).await;
        for (case, id) in OPENS.into_iter().zip(["C1", "D1", "C1", "D1"]) {
            c.run.send(Command::OpenChannel(id.into()));
            check(case, 60).await;
        }
        reconnect(&c.run).await;
        check(RECONNECT, 120).await;
        c.run.gateway(GatewayEvent::Disconnected {
            retry_in: Duration::from_secs(1),
        });
        c.run.settle().await;
        let quiet = Duration::from_secs(700);
        c.run.gateway(GatewayEvent::Away { quiet });
        c.run.gateway(GatewayEvent::Connected);
        check(LONG_GAP, 120).await;
        let mut asked = c.asked.lock().unwrap().clone();
        let all = asked.len();
        asked.sort();
        asked.dedup();
        assert_eq!(asked.len(), all, "somebody was asked twice");
    }
}

/// The network that just came back may still fail a call: the catch-up runs once more by
/// itself.
#[tokio::test(start_paused = true)]
async fn a_catch_up_that_misses_slack_runs_again() {
    let c = Census::start(store_with_workspace(), 1).await;
    c.run.until(|v| v.status == Status::Ready).await;
    c.run.gateway(GatewayEvent::Connected);
    c.after(60).await;
    let e = http_error().await;
    c.refuse.lock().unwrap().insert("counts".into(), vec![e]);
    c.run.gateway(GatewayEvent::Disconnected {
        retry_in: Duration::from_secs(1),
    });
    c.run.gateway(GatewayEvent::Connected);
    c.run.until(|v| v.status == Status::Offline).await;
    c.run.until(|v| v.status == Status::Ready).await;
}

/// No answer: nothing listens there.
async fn http_error() -> slack_api::Error {
    let session = slack_api::Session::new("t", "d");
    let nowhere = "http://127.0.0.1:1/api/".parse().unwrap();
    let client = slack_api::Client::new(session, nowhere, "test");
    let e = client.auth_test().await.unwrap_err();
    assert!(matches!(e, slack_api::Error::Http(_)), "{e:?}");
    e
}

/// A rate limited lookup is asked again after the wait; the names before and after it show as
/// they come.
#[tokio::test(start_paused = true)]
async fn a_limited_lookup_is_asked_again() {
    let c = Census::start(store_with_workspace(), 6).await;
    let limited = slack_api::Error::RateLimited {
        retry_after: Duration::from_secs(90),
    };
    c.refuse.lock().unwrap().insert("U2".into(), vec![limited]);
    let v = c.run.until(|v| v.status == Status::Ready).await;
    // Not an id, whatever is known yet.
    assert!(row(&v, "D1").name == "Unknown user" || row(&v, "D1").name == "Peer U2");
    c.run.until(|v| row(v, "D5").name == "Peer U6").await;
    c.after(10).await;
    assert_eq!(row(&c.run.core.view(), "D1").name, "Unknown user");
    assert_eq!(c.asked("U2"), 1);
    c.after(90).await;
    assert_eq!(row(&c.run.core.view(), "D1").name, "Peer U2");
    assert_eq!(c.asked("U2"), 2);
}

/// Several messages in a row from someone unknown: one call. Slack does not know them: no
/// further call for ten minutes, unless an event tells of them.
#[tokio::test(start_paused = true)]
async fn an_unknown_author_is_asked_once() {
    let c = Census::start(store_with_workspace(), 1).await;
    c.run.until(|v| v.status == Status::Ready).await;
    c.run.gateway(GatewayEvent::Connected);
    let nobody = || slack_api::Error::Slack {
        code: "user_not_found".into(),
    };
    let mut refuse = HashMap::new();
    refuse.insert("U9".to_string(), vec![nobody(), nobody()]);
    *c.refuse.lock().unwrap() = refuse;
    let burst = |from: usize| {
        for n in from..from + 5 {
            let ts = format!("17000009{n:02}.000100");
            c.run.event(new_message("C1", msg(&ts, "U9", "hi")));
        }
    };
    burst(0);
    c.after(5).await;
    assert_eq!(c.asked("U9"), 1);
    burst(10);
    c.after(5).await;
    assert_eq!(c.asked("U9"), 1, "remembered");
    c.run.event(Event::UserChange(user_of("U9", "Nia")));
    burst(20);
    c.after(5).await;
    assert_eq!(c.asked("U9"), 2, "an event told of them");
    c.after(600).await;
    burst(30);
    c.after(5).await;
    assert_eq!(c.asked("U9"), 3, "ten minutes on");
}
