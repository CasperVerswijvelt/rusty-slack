//! Profile popover data (D12): the user's local time, one `users.info` fetch for what the cache
//! lacks, the status line, and the Message button through `OpenDm`. A fake source, and the
//! demo's statuses. Paused tokio time, no network.

use chrono::{TimeZone, Utc};
use slack_api::{
    AuthTest, Conversation, ConversationCounts, ConversationKind as ConvKind, Counts, HistoryPage,
    Message, Team, ThreadCounts, User, UserBoot,
};
use slack_core::*;
use slack_store::{Store, WorkspaceRecord};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::Notify;

const ME: &str = "U0";
const T1: &str = "1700000100.000000";

/// Lets `secs` pass on tokio's paused clock and on the wall clock the core reads.
async fn pass_time(secs: u64) {
    slack_core::status::advance_test_clock(secs as i64);
    tokio::time::sleep(Duration::from_secs(secs)).await;
}

fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64
}

/// "HH:MM local time" in `tz` at `at`, and at each minute within 3 minutes of it.
fn labels(tz: &str, at: i64) -> Vec<String> {
    let tz: chrono_tz::Tz = tz.parse().unwrap();
    (-3..=3)
        .map(|k| {
            Utc.timestamp_opt(at + k * 60, 0)
                .unwrap()
                .with_timezone(&tz)
                .format("%H:%M local time")
                .to_string()
        })
        .collect()
}

#[derive(Default)]
struct Shared {
    info: Mutex<Vec<String>>,
    opened: Mutex<Vec<Vec<String>>>,
}

struct Fake(Arc<Shared>);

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

fn counts(id: &str) -> ConversationCounts {
    ConversationCounts {
        id: id.into(),
        has_unreads: false,
        mention_count: 0,
        latest: Some(T1.into()),
        last_read: Some(T1.into()),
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
        Ok(UserBoot {
            self_user: User {
                id: ME.into(),
                name: "me".into(),
                ..Default::default()
            },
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
            notify_prefs: Default::default(),
        })
    }
    async fn counts(&self) -> slack_api::Result<Counts> {
        Ok(Counts {
            channels: vec![counts("C1")],
            mpims: vec![],
            ims: vec![counts("D1")],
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
            messages: vec![Message {
                ts: T1.into(),
                user: Some("U1".into()),
                text: "hello".into(),
                ..Default::default()
            }],
            has_more: false,
            next_cursor: None,
        })
    }
    async fn user_info(&self, id: &str) -> slack_api::Result<User> {
        self.0.info.lock().unwrap().push(id.into());
        let mut u = User {
            id: id.into(),
            name: id.to_lowercase(),
            ..Default::default()
        };
        let at = now();
        match id {
            "U1" => u.display_name = Some("Ann".into()),
            // Every field, a status ending in an hour.
            "U2" => {
                u.real_name = Some("Sam Ng".into());
                u.title = Some("Designer".into());
                u.tz = Some("Pacific/Auckland".into());
                u.image_192 = Some("https://avatars.slack-edge.com/u2_192.png".into());
                u.avatar_url = Some("https://avatars.slack-edge.com/u2_72.png".into());
                (u.status_text, u.status_emoji, u.status_expiration) = (
                    Some("Away".into()),
                    Some(":palm_tree:".into()),
                    Some(at + 3600),
                );
            }
            // A status without an end, and one that ended.
            "U4" => {
                u.title = Some("Sales &amp; Support".into());
                u.tz = Some("Europe/Brussels".into());
                (u.status_text, u.status_emoji, u.status_expiration) =
                    (Some("Focus".into()), Some(":bus:".into()), Some(0));
            }
            "U5" => {
                (u.status_text, u.status_emoji, u.status_expiration) =
                    (Some("Old".into()), Some(":bus:".into()), Some(at - 60));
            }
            "U6" => {
                u.real_name = Some("Lee Vale".into());
                u.deleted = true;
            }
            // Nothing a profile shows: asked once, never again.
            _ => {}
        }
        Ok(u)
    }
    async fn open_conversation(&self, users: &[String]) -> slack_api::Result<String> {
        self.0.opened.lock().unwrap().push(users.to_vec());
        Ok("D9".into())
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
}

struct Run {
    core: Core,
    n: Arc<Notify>,
    s: Arc<Shared>,
}

impl Run {
    fn send(&self, cmd: Command) {
        self.core.send(cmd);
    }

    fn open(&self, user: &str) {
        self.send(Command::OpenProfile {
            user_id: user.into(),
        });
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

    /// The profile of `user` once it shows that user with a name from Slack.
    async fn profile(&self, user: &str) -> ProfileView {
        self.open(user);
        let v = self
            .until(|v| {
                v.profile
                    .as_ref()
                    .is_some_and(|p| p.user_id == user && p.name != user)
            })
            .await;
        v.profile.clone().unwrap()
    }
}

async fn start() -> Run {
    let s = Arc::new(Shared::default());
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
    let n = Arc::new(Notify::new());
    let notify = n.clone();
    let core = Core::start_in_runtime(
        store,
        Fake(s.clone()),
        chrono_tz::UTC,
        MediaOptions::default(),
        move || notify.notify_one(),
    );
    let run = Run { core, n, s };
    run.until(|v| v.status == Status::Ready).await;
    run
}

#[tokio::test(start_paused = true)]
async fn profile_local_time_uses_user_zone() {
    let r = start().await;
    let at = now();
    let p = r.profile("U2").await;
    assert_eq!(p.name, "Sam Ng");
    assert_eq!(p.title.as_deref(), Some("Designer"));
    assert!(
        labels("Pacific/Auckland", at).contains(&p.local_time_label),
        "{}",
        p.local_time_label
    );
    // The core's zone (UTC) is not the user's.
    assert!(!labels("UTC", at).contains(&p.local_time_label));
    // The label moves on while the profile stays open.
    pass_time(2 * 3600).await;
    let first = p.local_time_label.clone();
    let v = r
        .until(|v| {
            v.profile
                .as_ref()
                .is_some_and(|p| p.local_time_label != first)
        })
        .await;
    let label = v.profile.clone().unwrap().local_time_label;
    assert!(
        labels("Pacific/Auckland", at + 7200).contains(&label),
        "{label}"
    );
}

#[tokio::test(start_paused = true)]
async fn profile_title_is_unescaped() {
    let r = start().await;
    let p = r.profile("U4").await;
    assert_eq!(p.title.as_deref(), Some("Sales & Support"));
}

#[tokio::test(start_paused = true)]
async fn profile_fetches_missing_fields_once() {
    let r = start().await;
    let asked = |id: &str| r.s.info.lock().unwrap().iter().filter(|i| *i == id).count();
    // Not cached: one fetch, and the avatar is the 192 px image.
    let p = r.profile("U2").await;
    assert_eq!(
        p.avatar.map(|k| k.0),
        Some("https://avatars.slack-edge.com/u2_192.png".into())
    );
    assert_eq!(asked("U2"), 1);
    // Closing and opening again, and a user whose reply had none of the fields: no more calls.
    r.send(Command::CloseProfile);
    r.until(|v| v.profile.is_none()).await;
    r.open("U2");
    r.until(|v| v.profile.is_some()).await;
    assert_eq!(asked("U2"), 1);
    r.open("U3");
    r.until(|v| v.profile.as_ref().is_some_and(|p| p.user_id == "U3"))
        .await;
    r.send(Command::CloseProfile);
    r.open("U3");
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(asked("U3"), 1);
}

#[tokio::test(start_paused = true)]
async fn profile_shows_status_until_label() {
    let r = start().await;
    let p = r.profile("U2").await;
    let (emoji, text, until) = p.status.expect("a status");
    assert_eq!((emoji.name.as_str(), text.as_str()), ("palm_tree", "Away"));
    assert!(until.starts_with("Until "), "{until}");
    // No end: no label. An ended status shows nothing.
    let p = r.profile("U4").await;
    let (emoji, text, until) = p.status.expect("a status");
    assert_eq!(
        (emoji.name.as_str(), text.as_str(), until.as_str()),
        ("bus", "Focus", "")
    );
    let p = r.profile("U5").await;
    assert!(p.status.is_none());
    // Ends while the profile is open: gone without a new open.
    r.profile("U2").await;
    pass_time(3601).await;
    r.until(|v| v.profile.as_ref().is_some_and(|p| p.status.is_none()))
        .await;
}

#[tokio::test(start_paused = true)]
async fn profile_message_opens_existing_dm_or_creates_one() {
    let r = start().await;
    // U1 has a DM in the sidebar: the profile names it and Message opens it, no Slack call.
    let p = r.profile("U1").await;
    assert_eq!(p.dm_channel.as_deref(), Some("D1"));
    assert!(!p.is_self);
    r.send(Command::OpenDm {
        users: vec!["U1".into()],
    });
    let v = r
        .until(|v| v.selected.as_deref() == Some("D1") && v.profile.is_none())
        .await;
    assert_eq!(v.selected.as_deref(), Some("D1"));
    assert!(r.s.opened.lock().unwrap().is_empty());
    // U2 has none: Message asks Slack to open one.
    let p = r.profile("U2").await;
    assert_eq!(p.dm_channel, None);
    r.send(Command::OpenDm {
        users: vec!["U2".into()],
    });
    let v = r.until(|v| v.selected.as_deref() == Some("D9")).await;
    assert!(v.profile.is_none());
    assert_eq!(*r.s.opened.lock().unwrap(), vec![vec!["U2".to_string()]]);
    // The new DM shows in the profile from then on.
    let p = r.profile("U2").await;
    assert_eq!(p.dm_channel.as_deref(), Some("D9"));
    // Your own profile says so.
    r.open(ME);
    let v = r
        .until(|v| v.profile.as_ref().is_some_and(|p| p.user_id == ME))
        .await;
    assert!(v.profile.clone().unwrap().is_self);
}

#[tokio::test(start_paused = true)]
async fn profile_knows_a_deactivated_account() {
    let r = start().await;
    assert!(!r.profile("U1").await.deactivated);
    assert!(r.profile("U6").await.deactivated);
}

/// The demo has at least three users with a status, titles and zones, one status that ends a
/// few minutes in, and one of the people of the first view: the author of a pinned message.
#[tokio::test(start_paused = true)]
async fn demo_has_users_with_statuses() {
    let core = Core::start_demo_in_runtime(
        false,
        DemoWorkspace::Main,
        chrono_tz::Europe::Brussels,
        || {},
    );
    tokio::time::sleep(Duration::from_millis(50)).await;
    let profile = |id: &str| {
        core.send(Command::OpenProfile { user_id: id.into() });
        id.to_string()
    };
    let mut with_status = Vec::new();
    for id in (6..=17).map(|n| format!("UDEMO{n}")) {
        profile(&id);
        tokio::time::sleep(Duration::from_millis(50)).await;
        let p = core.view().profile.clone().expect("profile");
        assert_eq!(p.user_id, id);
        if let Some((_, _, until)) = &p.status {
            with_status.push((
                id,
                until.clone(),
                p.title.clone(),
                p.local_time_label.clone(),
            ));
        }
    }
    assert!(with_status.len() >= 3, "{with_status:?}");
    assert!(with_status.iter().all(|s| s.2.is_some() && !s.3.is_empty()));
    assert!(
        with_status.iter().any(|s| s.1.is_empty()),
        "one without an end"
    );
    assert!(
        with_status.iter().any(|s| s.1.starts_with("Until ")),
        "one with an end"
    );
    // Of the people of #firehose only the pinned author has one, and it does not end.
    for n in 1..=5 {
        let id = profile(&format!("UDEMO{n}"));
        tokio::time::sleep(Duration::from_millis(50)).await;
        let status = core.view().profile.clone().unwrap().status.clone();
        assert_eq!(
            status.map(|s| s.2.is_empty()),
            (n == 2).then_some(true),
            "{id}"
        );
    }
    // The expiring one ends a few minutes in.
    profile("UDEMO6");
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert!(core.view().profile.clone().unwrap().status.is_some());
    pass_time(10 * 60).await;
    assert!(core.view().profile.clone().unwrap().status.is_none());
}
