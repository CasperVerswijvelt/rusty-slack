//! Status (D8 to D11): clear-after math, presets, setting and clearing with rollback, status
//! emoji on rows and sidebar DM rows, local expiry and partial realtime events. A fake source
//! and a channel-fed gateway; paused tokio time, no network.

use chrono::TimeZone;
use chrono_tz::Europe::Brussels;
use slack_api::{
    AuthTest, Conversation, ConversationCounts, ConversationKind as ConvKind, Counts, Event,
    GatewayEvent, HistoryPage, Message, Team, ThreadCounts, User, UserBoot,
};
use slack_core::status::{ClearAfter, expiration, presets};
use slack_core::*;
use slack_store::{Store, WorkspaceRecord};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::Notify;
use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};

const ME: &str = "U0";
const T1: &str = "1700000100.000000";

fn local(y: i32, mo: u32, d: u32, h: u32, mi: u32, s: u32) -> chrono::DateTime<chrono_tz::Tz> {
    Brussels.with_ymd_and_hms(y, mo, d, h, mi, s).unwrap()
}

#[test]
fn clear_after_today_ends_at_local_midnight() {
    let end = |now| expiration(ClearAfter::Today, now);
    assert_eq!(
        end(local(2024, 3, 13, 10, 0, 0)),
        local(2024, 3, 13, 23, 59, 59).timestamp()
    );
    // The day clocks change: still the day's last second.
    assert_eq!(
        end(local(2024, 3, 31, 1, 30, 0)),
        local(2024, 3, 31, 23, 59, 59).timestamp()
    );
    assert_eq!(
        expiration(ClearAfter::Never, local(2024, 3, 13, 10, 0, 0)),
        0
    );
    let now = local(2024, 3, 13, 10, 0, 0);
    assert_eq!(
        expiration(ClearAfter::Minutes30, now),
        now.timestamp() + 1800
    );
    assert_eq!(expiration(ClearAfter::Hour1, now), now.timestamp() + 3600);
    assert_eq!(
        expiration(ClearAfter::Hours4, now),
        now.timestamp() + 14_400
    );
}

#[test]
fn clear_after_this_week_ends_friday_night() {
    let friday = local(2024, 3, 15, 23, 59, 59).timestamp();
    // Monday, Wednesday and Friday itself.
    for day in [11, 13, 15] {
        let now = local(2024, 3, day, 9, 0, 0);
        assert_eq!(expiration(ClearAfter::ThisWeek, now), friday, "day {day}");
    }
}

#[test]
fn clear_after_this_week_on_saturday_ends_sunday() {
    let sunday = local(2024, 3, 17, 23, 59, 59).timestamp();
    for day in [16, 17] {
        let now = local(2024, 3, day, 9, 0, 0);
        assert_eq!(expiration(ClearAfter::ThisWeek, now), sunday, "day {day}");
    }
}

#[test]
fn presets_match_slack_defaults() {
    let got: Vec<_> = presets()
        .iter()
        .map(|p| (p.emoji, p.text, p.clear))
        .collect();
    assert_eq!(
        got,
        vec![
            (":calendar:", "In a meeting", ClearAfter::Hour1),
            (":bus:", "Commuting", ClearAfter::Minutes30),
            (":face_with_thermometer:", "Out sick", ClearAfter::Today),
            (":palm_tree:", "Vacationing", ClearAfter::Never),
            (":house_with_garden:", "Working remotely", ClearAfter::Today),
        ]
    );
    let labels: Vec<_> = ClearAfter::ALL.iter().map(|c| c.label()).collect();
    assert_eq!(
        labels,
        [
            "Don't clear",
            "30 minutes",
            "1 hour",
            "4 hours",
            "Today",
            "This week"
        ]
    );
}

fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64
}

/// (text, emoji, expiration) of a `users.profile.set` call.
type Write = (String, String, i64);

#[derive(Default)]
struct Shared {
    writes: Mutex<Vec<Write>>,
    fail: AtomicBool,
    /// `users_profile_set_status` waits for `release` while set.
    hold: AtomicBool,
    release: Notify,
    /// The status U1 has at the first fetch: (emoji, expiration).
    u1_status: Mutex<Option<(String, i64)>>,
    /// The status you have at boot.
    me_status: Mutex<Option<(String, String, i64)>>,
}

struct Fake {
    s: Arc<Shared>,
    realtime: Mutex<Option<Realtime>>,
}

fn user(id: &str) -> User {
    User {
        id: id.into(),
        name: id.to_lowercase(),
        display_name: (id == "U1").then(|| "Ann".to_string()),
        tz: Some("Europe/Brussels".into()),
        avatar_url: Some("https://example.test/a.png".into()),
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
        let mut me = user(ME);
        if let Some((text, emoji, exp)) = self.s.me_status.lock().unwrap().clone() {
            (me.status_text, me.status_emoji, me.status_expiration) =
                (Some(text), Some(emoji), Some(exp));
        }
        Ok(UserBoot {
            self_user: me,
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
        channel: &str,
        _: u32,
        _: Option<&str>,
    ) -> slack_api::Result<HistoryPage> {
        let messages = match channel {
            "C1" => vec![Message {
                ts: T1.into(),
                user: Some("U1".into()),
                text: "hello".into(),
                ..Default::default()
            }],
            _ => vec![],
        };
        Ok(HistoryPage {
            messages,
            has_more: false,
            next_cursor: None,
        })
    }
    async fn user_info(&self, id: &str) -> slack_api::Result<User> {
        let mut u = user(id);
        if id == "U1"
            && let Some((emoji, exp)) = self.s.u1_status.lock().unwrap().clone()
        {
            (u.status_text, u.status_emoji, u.status_expiration) =
                (Some("Away".into()), Some(emoji), Some(exp));
        }
        Ok(u)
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
    async fn users_profile_set_status(
        &self,
        text: &str,
        emoji: &str,
        expiration: i64,
    ) -> slack_api::Result<()> {
        self.s
            .writes
            .lock()
            .unwrap()
            .push((text.into(), emoji.into(), expiration));
        if self.s.hold.load(Ordering::SeqCst) {
            self.s.release.notified().await;
        }
        if self.s.fail.load(Ordering::SeqCst) {
            return Err(slack_api::Error::Slack {
                code: "internal_error".into(),
            });
        }
        Ok(())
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

    fn event(&self, e: Event) {
        self.gw.send(GatewayEvent::Event(e)).unwrap();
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

    /// Opens C1 and waits for its message and its author's name.
    async fn open_general(&self) -> Arc<ViewState> {
        self.send(Command::OpenChannel("C1".into()));
        self.until(|v| v.messages.len() == 1 && v.messages[0].author == "Ann")
            .await
    }
}

async fn start(s: Shared) -> Run {
    let (tx, rx) = unbounded_channel();
    let s = Arc::new(s);
    let f = Fake {
        s: s.clone(),
        realtime: Mutex::new(Some(Realtime::from_channel(rx))),
    };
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
        f,
        chrono_tz::UTC,
        MediaOptions::default(),
        move || notify.notify_one(),
    );
    let run = Run { core, n, gw: tx, s };
    run.until(|v| v.status == Status::Ready).await;
    run.gw.send(GatewayEvent::Connected).unwrap();
    tokio::time::sleep(Duration::from_millis(50)).await;
    run
}

fn dm(v: &ViewState) -> &ChannelRow {
    v.sections
        .iter()
        .flat_map(|s| &s.rows)
        .find(|r| r.id == "D1")
        .expect("the DM row")
}

#[tokio::test(start_paused = true)]
async fn set_status_is_optimistic_and_reverts_on_error() {
    let s = Shared::default();
    s.hold.store(true, Ordering::SeqCst);
    s.fail.store(true, Ordering::SeqCst);
    let r = start(s).await;
    assert!(r.core.view().self_status.is_none());
    let at = now();
    r.send(Command::Availability(Availability::SetStatus {
        text: "In a meeting".into(),
        emoji: "calendar".into(),
        clear: ClearAfter::Hour1,
        pause: false,
    }));
    // Shown before Slack answered.
    let v = r.until(|v| v.self_status.is_some()).await;
    let st = v.self_status.clone().unwrap();
    assert_eq!(st.text, "In a meeting");
    assert_eq!(st.emoji.map(|e| e.name), Some("calendar".to_string()));
    assert!(st.until_label.starts_with("Until "));
    assert!(
        st.expires_at
            .is_some_and(|e| (at + 3590..=at + 3700).contains(&e))
    );
    let writes = r.s.writes.lock().unwrap().clone();
    assert_eq!(writes.len(), 1);
    assert_eq!(
        (writes[0].0.as_str(), writes[0].1.as_str()),
        ("In a meeting", ":calendar:")
    );
    assert!((at + 3590..=at + 3700).contains(&writes[0].2), "{writes:?}");
    // Refused: put back, with a toast.
    r.s.release.notify_one();
    let v = r
        .until(|v| v.self_status.is_none() && v.toast.is_some())
        .await;
    assert_eq!(
        v.toast.as_ref().unwrap().text,
        "Couldn't set the status. Slack had a problem. Please try again."
    );
}

#[tokio::test(start_paused = true)]
async fn clear_status_sends_empty_fields() {
    let s = Shared::default();
    *s.me_status.lock().unwrap() = Some(("Lunch".into(), ":pizza:".into(), 0));
    let r = start(s).await;
    r.until(|v| v.self_status.is_some()).await;
    r.send(Command::Availability(Availability::ClearStatus));
    r.until(|v| v.self_status.is_none()).await;
    assert_eq!(
        *r.s.writes.lock().unwrap(),
        vec![(String::new(), String::new(), 0)]
    );
}

#[tokio::test(start_paused = true)]
async fn expired_status_is_hidden_and_republished_at_expiry() {
    let s = Shared::default();
    *s.u1_status.lock().unwrap() = Some((":palm_tree:".into(), now() + 3600));
    let r = start(s).await;
    let v = r.open_general().await;
    let shown = |v: &ViewState| {
        (
            v.messages[0].author_status.clone().map(|c| c.emoji.name),
            dm(v).status.clone().map(|c| c.emoji.name),
        )
    };
    let palm = Some("palm_tree".to_string());
    assert_eq!(shown(&v), (palm.clone(), palm));
    // The end passes: rows and sidebar publish again without it.
    slack_core::status::advance_test_clock(3601);
    tokio::time::advance(Duration::from_secs(3601)).await;
    let v = r
        .until(|v| v.messages.len() == 1 && v.messages[0].author_status.is_none())
        .await;
    assert_eq!(shown(&v), (None, None));
}

/// "Until Friday" becomes "Until 12:00" on Friday, with no side view open.
#[tokio::test(start_paused = true)]
async fn the_until_label_changes_when_a_day_begins() {
    const DAY: i64 = 24 * 3600;
    let r = start(Shared::default()).await;
    let today = now() / DAY * DAY;
    r.send(Command::Availability(Availability::SetStatus {
        text: "Out".into(),
        emoji: "bus".into(),
        clear: ClearAfter::At(today + 3 * DAY + DAY / 2),
        pause: false,
    }));
    // Past a full minute, so the day is known.
    tokio::time::sleep(Duration::from_secs(61)).await;
    let until = || r.core.view().self_status.clone().unwrap().until_label;
    assert!(!until().contains(':'), "{}", until());
    slack_core::status::advance_test_clock(today + 3 * DAY + DAY / 4 - now());
    tokio::time::sleep(Duration::from_secs(61)).await;
    assert!(until().contains(':'), "{}", until());
}

fn event_user(id: &str, f: impl FnOnce(&mut User)) -> User {
    let mut u = User {
        id: id.into(),
        ..Default::default()
    };
    f(&mut u);
    u
}

#[tokio::test(start_paused = true)]
async fn user_change_updates_status_in_rows_and_sidebar() {
    let r = start(Shared::default()).await;
    let v = r.open_general().await;
    assert!(v.messages[0].author_status.is_none() && dm(&v).status.is_none());
    r.event(Event::UserChange(event_user("U1", |u| {
        u.name = "u1".into();
        u.display_name = Some("Ann".into());
        u.status_text = Some("Lunch".into());
        u.status_emoji = Some(":pizza:".into());
        u.status_expiration = Some(0);
    })));
    let v = r
        .until(|v| v.messages.len() == 1 && v.messages[0].author_status.is_some())
        .await;
    let pizza = v.messages[0].author_status.clone().unwrap().emoji;
    assert_eq!(
        (pizza.name.as_str(), pizza.unicode.is_some()),
        ("pizza", true)
    );
    assert_eq!(
        dm(&v).status.as_ref().map(|c| c.emoji.name.as_str()),
        Some("pizza")
    );
    // Cleared again.
    r.event(Event::UserChange(event_user("U1", |u| {
        u.name = "u1".into();
        u.display_name = Some("Ann".into());
        u.status_text = Some(String::new());
        u.status_emoji = Some(String::new());
        u.status_expiration = Some(0);
    })));
    let v = r
        .until(|v| v.messages.len() == 1 && v.messages[0].author_status.is_none())
        .await;
    assert!(dm(&v).status.is_none());
}

#[tokio::test(start_paused = true)]
async fn partial_status_event_merges_into_known_user() {
    let r = start(Shared::default()).await;
    r.open_general().await;
    // No handle, no names: only the status.
    r.event(Event::UserStatusChanged(event_user("U1", |u| {
        u.status_text = Some("Away".into());
        u.status_emoji = Some(":bus:".into());
    })));
    let v = r
        .until(|v| v.messages.len() == 1 && v.messages[0].author_status.is_some())
        .await;
    // The name stays.
    assert_eq!(v.messages[0].author, "Ann");
    assert_eq!(dm(&v).name, "Ann");
    // A profile event without a status leaves the status alone.
    r.event(Event::UserProfileChanged(event_user("U1", |u| {
        u.title = Some("Engineer".into());
    })));
    tokio::time::sleep(Duration::from_millis(50)).await;
    let v = r.core.view();
    assert_eq!(v.messages[0].author, "Ann");
    assert_eq!(
        v.messages[0]
            .author_status
            .as_ref()
            .map(|c| c.emoji.name.as_str()),
        Some("bus")
    );
    // An unknown user is not added.
    r.event(Event::UserStatusChanged(event_user("U9", |u| {
        u.status_emoji = Some(":bus:".into());
    })));
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(r.core.view().messages[0].author, "Ann");
}

#[tokio::test(start_paused = true)]
async fn status_now_follows_wall_clock() {
    // Tokio's clock runs ahead (after a long sleep it would run behind): the expiration sent
    // to Slack still comes from the wall clock.
    let r = start(Shared::default()).await;
    tokio::time::advance(Duration::from_secs(36_000)).await;
    let at = now();
    r.send(Command::Availability(Availability::SetStatus {
        text: "Away".into(),
        emoji: "palm_tree".into(),
        clear: ClearAfter::Hour1,
        pause: false,
    }));
    r.until(|v| v.self_status.is_some()).await;
    let writes = r.s.writes.lock().unwrap().clone();
    assert!((at + 3590..=at + 3700).contains(&writes[0].2), "{writes:?}");
}

#[tokio::test(start_paused = true)]
async fn editing_timed_status_keeps_its_end() {
    let s = Shared::default();
    let end = now() + 3 * 3600;
    *s.me_status.lock().unwrap() = Some(("Lunch".into(), ":pizza:".into(), end));
    let r = start(s).await;
    let v = r.until(|v| v.self_status.is_some()).await;
    let st = v.self_status.clone().unwrap();
    assert_eq!(st.expires_at, Some(end));
    assert!(st.end_label.contains(" at "), "{}", st.end_label);
    r.send(Command::Availability(Availability::SetStatus {
        text: "Late lunch".into(),
        emoji: "pizza".into(),
        clear: ClearAfter::At(end),
        pause: false,
    }));
    r.until(|v| {
        v.self_status
            .as_ref()
            .is_some_and(|s| s.text == "Late lunch")
    })
    .await;
    let writes = r.s.writes.lock().unwrap().clone();
    assert_eq!(writes[0].2, end, "{writes:?}");
}

/// The hover label is in your zone and on your clock, and follows a change of only the text,
/// the end or the clock, in rows that are kept otherwise.
#[tokio::test(start_paused = true)]
async fn status_label_follows_text_end_and_clock() {
    let r = start(Shared::default()).await;
    r.open_general().await;
    let status = |text: &str, end: i64| {
        let text = text.to_string();
        r.event(Event::UserStatusChanged(event_user("U1", |u| {
            u.tz = Some("Pacific/Auckland".into());
            u.status_text = Some(text);
            u.status_emoji = Some(":bus:".into());
            u.status_expiration = Some(end);
        })));
    };
    let shows = |want: String| {
        let r = &r;
        async move {
            r.until(|v| {
                let row = v.messages.first().and_then(|m| m.author_status.as_ref());
                let labels = [row, dm(v).status.as_ref()];
                labels.iter().all(|c| c.is_some_and(|c| c.label == want))
            })
            .await
        }
    };
    status("Away", 0);
    shows("Away".into()).await;
    status("Commuting", 0);
    shows("Commuting".into()).await;
    let end = now() + 3600;
    status("Commuting", end);
    let (at, today) = (
        Brussels.timestamp_opt(end, 0).unwrap(),
        Brussels.timestamp_opt(now(), 0).unwrap(),
    );
    let until = |time: &str| match at.date_naive() == today.date_naive() {
        true => format!("Commuting \u{b7} Until {}", at.format(time)),
        false => format!("Commuting \u{b7} Until {}", at.format("%A")),
    };
    shows(until("%H:%M")).await;
    r.send(Command::SetDisplay(Display {
        clock: HourClock::Twelve,
        ..Default::default()
    }));
    shows(until("%-I:%M %p")).await;
}

/// The profile menu's header and its "Profile" item.
#[tokio::test(start_paused = true)]
async fn view_carries_your_id_and_name() {
    let r = start(Shared::default()).await;
    let v = r.until(|v| !v.self_name.is_empty()).await;
    assert_eq!(v.self_id.as_deref(), Some(ME));
    assert_eq!(v.self_name, user(ME).name);
}
