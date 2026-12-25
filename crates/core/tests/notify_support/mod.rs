//! A fake Slack for the notification pref tests: channels C1 (#general) and C2 (#project), the
//! DM D1 with Ann and the group DM G1 (you, Ann, Bob); boot prefs, a `users.prefs.get` answer,
//! user groups, and every pref write logged, held or refused; a channel-fed gateway. Paused
//! tokio time, no network.

#![allow(dead_code)]

use serde_json::{Map, Value};
use slack_api::{
    AuthTest, Conversation, ConversationCounts, ConversationKind as ConvKind, Counts, DndInfo,
    Event, GatewayEvent, HistoryPage, Message, NotifyTarget, Team, ThreadCounts, User, UserBoot,
    UserGroup,
};
use slack_core::*;
use slack_store::{Store, WorkspaceRecord};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::Notify;
use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};

pub const ME: &str = "U0";

#[derive(Default)]
pub struct Shared {
    /// The prefs boot carries (`notify_prefs`, `channel_sort`, and the mute lists from them).
    pub boot: Mutex<Map<String, Value>>,
    /// What `users.prefs.get` answers; `None` fails it.
    pub prefs: Mutex<Option<Map<String, Value>>>,
    /// The names of each `users.prefs.get`, comma joined.
    pub prefs_calls: Mutex<Vec<String>>,
    pub groups: Mutex<Vec<UserGroup>>,
    /// The `include_users` of each `usergroups.list`.
    pub group_calls: Mutex<Vec<bool>>,
    /// The writes in order: `notify <name> <channel|global> <value> sync=<bool>`,
    /// `pref <name> <value>`, `prefs <json>`, `status <emoji> <text>`, `snooze <minutes>` and
    /// `end snooze`.
    pub writes: Mutex<Vec<String>>,
    /// The error code every write answers with.
    pub write_error: Mutex<Option<&'static str>>,
    /// Writes that start with this are refused.
    pub refuse: Mutex<Option<&'static str>>,
    /// Writes wait for `release` while set.
    pub hold: AtomicBool,
    pub release: Notify,
    pub boots: AtomicUsize,
    /// What `dnd.info` answers; `None` fails it. A pause or resume Slack takes changes it.
    pub dnd: Mutex<Option<DndInfo>>,
    pub dnd_calls: AtomicUsize,
    /// `dnd.info` waits for `release_dnd` while set, with the answer it had when asked.
    pub hold_dnd: AtomicBool,
    pub release_dnd: Notify,
    /// The same for `dnd.info` of someone else, and who was asked after.
    pub dnd_of: Mutex<Option<DndInfo>>,
    pub dnd_of_calls: Mutex<Vec<String>>,
    pub hold_dnd_of: AtomicBool,
    pub release_dnd_of: Notify,
    /// The same for boot and for `users.prefs.get`.
    pub hold_boot: AtomicBool,
    pub release_boot: Notify,
    pub hold_prefs: AtomicBool,
    pub release_prefs: Notify,
    /// The source is the demo, which may write VIPs.
    pub demo: bool,
}

pub fn prefs(pairs: &[(&str, Value)]) -> Map<String, Value> {
    pairs
        .iter()
        .map(|(n, v)| (n.to_string(), v.clone()))
        .collect()
}

/// `all_notifications_prefs` as Slack sends it: JSON text.
pub fn all(v: Value) -> (&'static str, Value) {
    ("all_notifications_prefs", Value::String(v.to_string()))
}

pub fn group(id: &str, users: &[&str]) -> UserGroup {
    UserGroup {
        id: id.into(),
        handle: id.to_lowercase(),
        name: id.into(),
        description: String::new(),
        user_count: users.len() as u32,
        users: users.iter().map(|u| u.to_string()).collect(),
    }
}

impl Shared {
    pub fn with_boot(pairs: &[(&str, Value)]) -> Shared {
        let s = Shared::default();
        *s.boot.lock().unwrap() = prefs(pairs);
        s
    }

    pub fn writes(&self) -> Vec<String> {
        self.writes.lock().unwrap().clone()
    }

    fn paused(&self, info: DndInfo) {
        if let Some(d) = &mut *self.dnd.lock().unwrap() {
            *d = info;
        }
    }
}

struct Fake {
    s: Arc<Shared>,
    realtime: Mutex<Option<Realtime>>,
}

fn user(id: &str) -> User {
    let name = match id {
        "U0" => "Me",
        "U1" => "Ann",
        "U2" => "Bob",
        _ => "Someone",
    };
    User {
        id: id.into(),
        name: id.to_lowercase(),
        display_name: Some(name.into()),
        ..Default::default()
    }
}

fn conv(id: &str, name: &str, kind: ConvKind, peer: Option<&str>) -> Conversation {
    Conversation {
        id: id.into(),
        name: name.into(),
        kind,
        is_private: kind != ConvKind::Channel,
        is_archived: false,
        is_member: true,
        is_open: Some(true),
        is_general: None,
        user: peer.map(Into::into),
        members: if kind == ConvKind::Mpim {
            vec![ME.into(), "U1".into(), "U2".into()]
        } else {
            vec![]
        },
        latest: None,
        last_read: None,
    }
}

fn counts(id: &str) -> ConversationCounts {
    ConversationCounts {
        id: id.into(),
        has_unreads: false,
        mention_count: 0,
        latest: None,
        last_read: None,
    }
}

fn slack(code: &str) -> slack_api::Error {
    slack_api::Error::Slack { code: code.into() }
}

impl Fake {
    async fn write(&self, call: String) -> slack_api::Result<()> {
        self.s.writes.lock().unwrap().push(call.clone());
        if self.s.hold.load(Ordering::SeqCst) {
            self.s.release.notified().await;
        }
        if (*self.s.refuse.lock().unwrap()).is_some_and(|p| call.starts_with(p)) {
            return Err(slack("internal_error"));
        }
        match *self.s.write_error.lock().unwrap() {
            Some(code) => Err(slack(code)),
            None => Ok(()),
        }
    }
}

impl AppSource for Fake {}
impl slack_core::ChannelAdminSource for Fake {}
impl PeopleSource for Fake {}

impl SlackSource for Fake {
    fn demo_dialogs(&self) -> bool {
        self.s.demo
    }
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
        self.s.boots.fetch_add(1, Ordering::SeqCst);
        let mut boot = self.s.boot.lock().unwrap().clone();
        if self.s.hold_boot.load(Ordering::SeqCst) {
            self.s.release_boot.notified().await;
        }
        let sort = boot.remove("channel_sort");
        let muted: BTreeMap<String, Vec<String>> = boot
            .iter()
            .filter_map(|(n, v)| Some((n.clone(), slack_api::muted_in_pref(n, v)?)))
            .collect();
        Ok(UserBoot {
            self_user: user(ME),
            team: Team {
                id: "T1".into(),
                name: "Acme".into(),
                domain: None,
                url: None,
                icon: None,
            },
            channels: vec![
                conv("C1", "general", ConvKind::Channel, None),
                conv("C2", "project", ConvKind::Channel, None),
                conv("G1", "mpdm-me--ann--bob-1", ConvKind::Mpim, None),
            ],
            ims: vec![conv("D1", "", ConvKind::Im, Some("U1"))],
            mpims: vec![],
            is_open: vec!["D1".into(), "G1".into()],
            muted,
            channel_sort: sort.and_then(|s| Some(s.as_str()?.to_owned())),
            sidebar_behavior: None,
            enterprise_id: None,
            notify_prefs: boot,
        })
    }
    async fn counts(&self) -> slack_api::Result<Counts> {
        Ok(Counts {
            channels: ["C1", "C2"].map(counts).to_vec(),
            mpims: vec![counts("G1")],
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
        channel: &str,
        _: &str,
        _: u32,
        _: Option<&str>,
    ) -> slack_api::Result<HistoryPage> {
        self.conversation_history(channel, 0, None).await
    }
    async fn post_message(
        &self,
        _: &str,
        _: &str,
        _: Option<&str>,
        _: bool,
    ) -> slack_api::Result<Message> {
        Err(slack_api::Error::Unsupported)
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
    async fn users_prefs_get(&self, names: &[&str]) -> slack_api::Result<Map<String, Value>> {
        self.s.prefs_calls.lock().unwrap().push(names.join(","));
        let answer = self.s.prefs.lock().unwrap().clone();
        if self.s.hold_prefs.load(Ordering::SeqCst) {
            self.s.release_prefs.notified().await;
        }
        answer.ok_or(slack_api::Error::Unsupported)
    }
    async fn prefs_set(&self, name: &str, value: &str) -> slack_api::Result<()> {
        self.write(format!("pref {name} {value}")).await
    }
    async fn prefs_set_notification(
        &self,
        name: &str,
        value: &str,
        target: &NotifyTarget,
        sync: bool,
    ) -> slack_api::Result<()> {
        let to = match target {
            NotifyTarget::Global => "global",
            NotifyTarget::Channel(id) => id.as_str(),
        };
        self.write(format!("notify {name} {to} {value} sync={sync}"))
            .await
    }
    async fn prefs_set_many(&self, prefs: &Map<String, Value>) -> slack_api::Result<()> {
        let json = serde_json::to_string(prefs).unwrap();
        self.write(format!("prefs {json}")).await
    }
    async fn users_profile_set_status(
        &self,
        text: &str,
        emoji: &str,
        _: i64,
    ) -> slack_api::Result<()> {
        let call = format!("status {emoji} {text}");
        self.write(call.trim_end().into()).await
    }
    async fn dnd_info(&self) -> slack_api::Result<DndInfo> {
        self.s.dnd_calls.fetch_add(1, Ordering::SeqCst);
        let answer = self.s.dnd.lock().unwrap().clone();
        if self.s.hold_dnd.load(Ordering::SeqCst) {
            self.s.release_dnd.notified().await;
        }
        answer.ok_or(slack_api::Error::Unsupported)
    }
    async fn dnd_info_of(&self, user: &str) -> slack_api::Result<DndInfo> {
        self.s.dnd_of_calls.lock().unwrap().push(user.into());
        let answer = self.s.dnd_of.lock().unwrap().clone();
        if self.s.hold_dnd_of.load(Ordering::SeqCst) {
            self.s.release_dnd_of.notified().await;
        }
        answer.ok_or(slack_api::Error::Unsupported)
    }
    async fn dnd_set_snooze(&self, minutes: u32) -> slack_api::Result<DndInfo> {
        self.write(format!("snooze {minutes}")).await?;
        let end = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs() as i64
            + i64::from(minutes) * 60;
        let info = DndInfo {
            snooze_enabled: true,
            snooze_end: Some(end),
            ..Default::default()
        };
        self.s.paused(info.clone());
        Ok(info)
    }
    async fn dnd_end_snooze(&self) -> slack_api::Result<()> {
        self.write("end snooze".into()).await?;
        self.s.paused(DndInfo::default());
        Ok(())
    }
    async fn usergroups_list(&self, include_users: bool) -> slack_api::Result<Vec<UserGroup>> {
        self.s.group_calls.lock().unwrap().push(include_users);
        Ok(self.s.groups.lock().unwrap().clone())
    }
    fn realtime(&self, _: &str) -> Option<Realtime> {
        self.realtime.lock().unwrap().take()
    }
}

pub struct Run {
    pub core: Core,
    pub n: Arc<Notify>,
    gw: UnboundedSender<GatewayEvent>,
    pub s: Arc<Shared>,
    ts: AtomicU64,
}

impl Run {
    pub fn send(&self, cmd: Command) {
        self.core.send(cmd);
    }

    pub fn event(&self, e: Event) {
        self.gateway(GatewayEvent::Event(e));
    }

    pub fn gateway(&self, e: GatewayEvent) {
        self.gw.send(e).unwrap();
    }

    /// The live connection breaks and comes back.
    pub fn reconnect(&self) {
        let retry_in = Duration::from_secs(1);
        self.gateway(GatewayEvent::Disconnected { retry_in });
        self.gateway(GatewayEvent::Connected);
    }

    pub fn pref(&self, name: &str, value: Value) {
        self.event(Event::PrefChange {
            name: name.into(),
            value,
        });
    }

    /// A new message from `user` in `channel` with a fresh ts; `thread` makes it a reply.
    pub fn say_in(&self, channel: &str, user: &str, text: &str, thread: Option<&str>) {
        let n = self.ts.fetch_add(1, Ordering::SeqCst);
        self.event(Event::Message {
            channel: channel.into(),
            message: Message {
                ts: format!("1700000{n:03}.000100"),
                user: Some(user.into()),
                text: text.into(),
                thread_ts: thread.map(Into::into),
                ..Default::default()
            },
        });
    }

    pub fn say(&self, channel: &str, user: &str, text: &str) {
        self.say_in(channel, user, text, None);
    }

    /// The bodies notified since the last call.
    pub async fn notified(&self) -> Vec<String> {
        self.settle().await;
        self.core
            .take_notifications()
            .into_iter()
            .map(|n| n.body)
            .collect()
    }

    pub async fn until(&self, pred: impl Fn(&ViewState) -> bool) -> Arc<ViewState> {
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

    /// Waits until the fake Slack is as `pred` says.
    pub async fn when(&self, pred: impl Fn(&Shared) -> bool) {
        let wait = async {
            while !pred(&self.s) {
                tokio::time::sleep(Duration::from_millis(1)).await;
            }
        };
        let seen = tokio::time::timeout(Duration::from_secs(20), wait).await;
        assert!(seen.is_ok(), "Slack was asked: {:?}", self.s.writes());
    }

    /// Opens `conversation` and waits for its bell.
    pub async fn open(&self, conversation: &str) -> Arc<ViewState> {
        self.send(Command::OpenChannel(conversation.into()));
        self.until(|v| v.selected.as_deref() == Some(conversation) && v.bell.is_some())
            .await
    }

    /// Lets queued calls and publishes finish (paused time).
    pub async fn settle(&self) {
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

pub async fn start(s: Shared) -> Run {
    start_with(s, Store::open_in_memory().unwrap()).await
}

/// Starts on what `store` holds.
pub async fn start_with(s: Shared, store: Store) -> Run {
    let run = start_offline(s, store).await;
    run.gateway(GatewayEvent::Connected);
    run.settle().await;
    run
}

/// [`start_with`], before the gateway connects.
pub async fn start_offline(s: Shared, store: Store) -> Run {
    let (tx, rx) = unbounded_channel();
    let s = Arc::new(s);
    let f = Fake {
        s: s.clone(),
        realtime: Mutex::new(Some(Realtime::from_channel(rx))),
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
    let n = Arc::new(Notify::new());
    let notify = n.clone();
    let core = Core::start_in_runtime(
        store,
        f,
        chrono_tz::UTC,
        MediaOptions::default(),
        move || notify.notify_one(),
    );
    let run = Run {
        core,
        n,
        gw: tx,
        s,
        ts: AtomicU64::new(100),
    };
    run.until(|v| v.status == Status::Ready).await;
    run
}
