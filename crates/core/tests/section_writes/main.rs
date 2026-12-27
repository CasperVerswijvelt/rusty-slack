//! Section commands, the toast, section events and the demo sections, against a fake source
//! and a channel-fed gateway. Paused tokio time, no network.

use slack_api::{
    AuthTest, ChannelSection, Conversation, ConversationKind as ApiKind, Counts, Event,
    GatewayEvent, HistoryPage, Message, SectionKind as ApiSectionKind, SectionsPage, Team, User,
    UserBoot,
};
use slack_core::*;
use slack_store::{Store, WorkspaceRecord};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};
use tokio::sync::{Notify, Semaphore};

const ME: &str = "U0";

type Pairs = Vec<(String, Vec<String>)>;

#[derive(Debug, Clone, PartialEq, Eq)]
enum Call {
    /// Name and emoji.
    Create(String, String),
    Rename(String, String, String),
    Delete(String),
    Move {
        insert: Pairs,
        remove: Pairs,
    },
    Star(String, bool),
    Pref(String, String),
}

struct Fake {
    /// No section list: fallback mode.
    no_sections: bool,
    /// Every write fails.
    fail: Arc<AtomicBool>,
    /// Only the star of this conversation fails.
    fail_star: Option<String>,
    /// The error it fails with.
    fail_star_code: &'static str,
    /// Writes fail with a dead session instead.
    auth_dead: bool,
    /// A create is taken, but its answer lacks the id.
    unnamed: bool,
    /// `channel_sort` in every boot.
    channel_sort: Option<String>,
    boots: AtomicUsize,
    /// When set, every boot after the first waits for a permit.
    boot_gate: Arc<Mutex<Option<Arc<Semaphore>>>>,
    /// When set, every write waits for a permit before it answers.
    gate: Option<Arc<Semaphore>>,
    calls: Arc<Mutex<Vec<Call>>>,
    realtime: Mutex<Option<Realtime>>,
    /// The section list every fetch returns.
    sections: Vec<ChannelSection>,
    /// What a later fetch returns instead.
    later_sections: Arc<Mutex<Option<Vec<ChannelSection>>>>,
    /// When set, a section list waits for a permit; it holds what was true when asked.
    sections_gate: Arc<Mutex<Option<Arc<Semaphore>>>>,
    /// What `stars.list` holds, one conversation per page; `None`: it is unsupported.
    star_list: Option<Vec<String>>,
    /// The `stars.list` page that fails with a rate limit.
    star_list_fails_at: Option<u32>,
    /// A direct message with a bot (U9) is in the boot, and U9 is a bot.
    bot_dm: bool,
    /// `stars.list` waits for a permit before it answers.
    list_gate: Option<Arc<Semaphore>>,
    /// `stars.list` always reports another page; `list_reads` counts the pages asked.
    star_list_endless: bool,
    list_reads: Arc<AtomicUsize>,
    /// `conversations.info` calls (it answers nothing).
    info_calls: Arc<AtomicUsize>,
}

impl Fake {
    async fn write(&self, c: Call) -> slack_api::Result<()> {
        self.calls.lock().unwrap().push(c);
        if let Some(g) = &self.gate {
            g.acquire().await.unwrap().forget();
        }
        if self.fail.load(Ordering::SeqCst) && self.auth_dead {
            return Err(slack_api::Error::InvalidAuth);
        }
        if self.fail.load(Ordering::SeqCst) {
            return Err(slack_api::Error::Slack {
                code: "internal_error".into(),
            });
        }
        Ok(())
    }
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

fn empty_page() -> HistoryPage {
    HistoryPage {
        messages: vec![],
        has_more: false,
        next_cursor: None,
    }
}

fn api_sec(
    id: &str,
    name: &str,
    kind: ApiSectionKind,
    next: Option<&str>,
    channels: &[&str],
) -> ChannelSection {
    ChannelSection {
        id: id.into(),
        name: name.into(),
        kind,
        emoji: String::new(),
        next_id: next.map(Into::into),
        last_updated: None,
        is_redacted: false,
        channel_ids: channels.iter().map(|c| c.to_string()).collect(),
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
        if self.boots.fetch_add(1, Ordering::SeqCst) > 0 {
            let gate = self.boot_gate.lock().unwrap().clone();
            if let Some(g) = gate {
                g.acquire().await.unwrap().forget();
            }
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
            channels: vec![
                api_conv("C1", "general", ApiKind::Channel, None),
                api_conv("C2", "random", ApiKind::Channel, None),
                api_conv("C3", "design", ApiKind::Channel, None),
            ],
            ims: [("D1", "U1")]
                .into_iter()
                .chain(self.bot_dm.then_some(("D9", "U9")))
                .map(|(d, u)| api_conv(d, "", ApiKind::Im, Some(u)))
                .collect(),
            mpims: vec![],
            is_open: ["D1", "D9"]
                .map(Into::into)
                .into_iter()
                .take(1 + self.bot_dm as usize)
                .collect(),
            muted: Default::default(),
            channel_sort: self.channel_sort.clone(),
            sidebar_behavior: None,
            enterprise_id: None,
            notify_prefs: Default::default(),
        })
    }
    async fn counts(&self) -> slack_api::Result<Counts> {
        Ok(Counts {
            channels: vec![],
            mpims: vec![],
            ims: vec![],
            threads: Default::default(),
        })
    }
    async fn conversation_history(
        &self,
        _: &str,
        _: u32,
        _: Option<&str>,
    ) -> slack_api::Result<HistoryPage> {
        Ok(empty_page())
    }
    async fn user_info(&self, id: &str) -> slack_api::Result<User> {
        Ok(User {
            is_bot: id == "U9",
            ..user(id)
        })
    }
    async fn history_range(
        &self,
        _: &str,
        _: Option<&str>,
        _: Option<&str>,
        _: bool,
        _: u32,
    ) -> slack_api::Result<HistoryPage> {
        Ok(empty_page())
    }
    async fn replies(
        &self,
        _: &str,
        _: &str,
        _: u32,
        _: Option<&str>,
    ) -> slack_api::Result<HistoryPage> {
        Ok(empty_page())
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
        Err(slack_api::Error::Slack {
            code: "not_used".into(),
        })
    }
    async fn channel_sections(&self, _: Option<&str>) -> slack_api::Result<SectionsPage> {
        if self.no_sections {
            return Err(slack_api::Error::Unsupported);
        }
        let later = self.later_sections.lock().unwrap().clone();
        let sections = later.unwrap_or_else(|| self.sections.clone());
        let gate = self.sections_gate.lock().unwrap().clone();
        if let Some(g) = gate {
            g.acquire().await.unwrap().forget();
        }
        Ok(SectionsPage {
            sections,
            next_cursor: None,
        })
    }
    async fn create_section(&self, name: &str, emoji: &str) -> slack_api::Result<String> {
        self.write(Call::Create(name.into(), emoji.into())).await?;
        Ok(if self.unnamed { "" } else { "LNEW" }.into())
    }
    async fn rename_section(&self, id: &str, name: &str, emoji: &str) -> slack_api::Result<()> {
        self.write(Call::Rename(id.into(), name.into(), emoji.into()))
            .await
    }
    async fn delete_section(&self, id: &str) -> slack_api::Result<()> {
        self.write(Call::Delete(id.into())).await
    }
    async fn move_channels(
        &self,
        insert: &[(String, Vec<String>)],
        remove: &[(String, Vec<String>)],
    ) -> slack_api::Result<()> {
        self.write(Call::Move {
            insert: insert.to_vec(),
            remove: remove.to_vec(),
        })
        .await
    }
    async fn conversation_info(&self, _: &str) -> slack_api::Result<slack_api::ConversationInfo> {
        self.info_calls.fetch_add(1, Ordering::SeqCst);
        Err(slack_api::Error::Unsupported)
    }
    async fn starred_page(&self, page: u32) -> slack_api::Result<slack_api::StarsPage> {
        if let Some(g) = &self.list_gate {
            g.acquire().await.unwrap().forget();
        }
        let list = self
            .star_list
            .as_ref()
            .ok_or(slack_api::Error::Unsupported)?;
        if self.star_list_fails_at == Some(page) {
            return Err(slack_api::Error::RateLimited {
                retry_after: Duration::from_secs(1),
            });
        }
        if self.star_list_endless {
            self.list_reads.fetch_add(1, Ordering::SeqCst);
            return Ok(slack_api::StarsPage {
                channels: vec!["C3".into()],
                next_page: Some(page + 1),
            });
        }
        Ok(slack_api::StarsPage {
            channels: list.get(page as usize - 1).cloned().into_iter().collect(),
            next_page: ((page as usize) < list.len()).then_some(page + 1),
        })
    }
    async fn set_star(&self, channel: &str, starred: bool) -> slack_api::Result<()> {
        self.write(Call::Star(channel.into(), starred)).await?;
        if self.fail_star.as_deref() == Some(channel) {
            return Err(slack_api::Error::Slack {
                code: self.fail_star_code.into(),
            });
        }
        Ok(())
    }
    async fn prefs_set(&self, name: &str, value: &str) -> slack_api::Result<()> {
        self.write(Call::Pref(name.into(), value.into())).await
    }
    fn realtime(&self, _: &str) -> Option<Realtime> {
        self.realtime.lock().unwrap().take()
    }
}

fn fake() -> (Fake, UnboundedSender<GatewayEvent>) {
    let (tx, rx) = unbounded_channel();
    let f = Fake {
        no_sections: false,
        fail: Arc::default(),
        fail_star: None,
        fail_star_code: "internal_error",
        auth_dead: false,
        unnamed: false,
        channel_sort: None,
        boots: AtomicUsize::new(0),
        boot_gate: Arc::default(),
        gate: None,
        calls: Arc::default(),
        realtime: Mutex::new(Some(Realtime::from_channel(rx))),
        star_list: None,
        star_list_fails_at: None,
        bot_dm: false,
        list_gate: None,
        star_list_endless: false,
        list_reads: Arc::default(),
        info_calls: Arc::default(),
        later_sections: Arc::default(),
        sections_gate: Arc::default(),
        sections: vec![
            api_sec("LST", "", ApiSectionKind::Stars, Some("LPR"), &["C1", "D1"]),
            ChannelSection {
                emoji: "rocket".into(),
                ..api_sec(
                    "LPR",
                    "Projects",
                    ApiSectionKind::Standard,
                    Some("LCH"),
                    &["C2"],
                )
            },
            api_sec("LCH", "", ApiSectionKind::Channels, Some("LDM"), &[]),
            api_sec("LDM", "", ApiSectionKind::DirectMessages, None, &[]),
        ],
    };
    (f, tx)
}

/// C2 listed in Projects and in Team after it, plus an empty Later section.
fn two_listings(f: &mut Fake) {
    f.sections[1].next_id = Some("LTM".into());
    f.sections.insert(
        2,
        api_sec(
            "LTM",
            "Team",
            ApiSectionKind::Standard,
            Some("LLA"),
            &["C2"],
        ),
    );
    f.sections.insert(
        3,
        api_sec("LLA", "Later", ApiSectionKind::Standard, Some("LCH"), &[]),
    );
}

fn store() -> Store {
    seeded(Store::open_in_memory().unwrap())
}

fn seeded(store: Store) -> Store {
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
    calls: Arc<Mutex<Vec<Call>>>,
}

impl Run {
    fn send(&self, cmd: Command) {
        self.core.send(cmd);
    }

    fn event(&self, e: Event) {
        self.gw.send(GatewayEvent::Event(e)).unwrap();
    }

    fn calls(&self) -> Vec<Call> {
        self.calls.lock().unwrap().clone()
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
        match tokio::time::timeout(Duration::from_secs(4), wait).await {
            Ok(v) => v,
            Err(_) => panic!("no matching publish; last view: {:?}", self.core.view()),
        }
    }

    async fn settle(&self) {
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

async fn start(f: Fake, gw: UnboundedSender<GatewayEvent>) -> Run {
    start_on(store(), f, gw).await
}

async fn start_on(store: Store, f: Fake, gw: UnboundedSender<GatewayEvent>) -> Run {
    let n = Arc::new(Notify::new());
    let notify = n.clone();
    let calls = f.calls.clone();
    let core = Core::start_in_runtime(
        store,
        f,
        chrono_tz::UTC,
        MediaOptions::default(),
        move || notify.notify_one(),
    );
    let run = Run { core, n, gw, calls };
    run.until(|v| v.status == Status::Ready).await;
    run.gw.send(GatewayEvent::Connected).unwrap();
    run.settle().await;
    run
}

/// The section (by id) the row `id` shows in.
fn section_of(v: &ViewState, id: &str) -> Option<String> {
    v.sections
        .iter()
        .find(|s| s.rows.iter().any(|r| r.id == id))
        .map(|s| s.id.clone())
}

fn titles(v: &ViewState) -> Vec<&str> {
    v.sections.iter().map(|s| s.title.as_str()).collect()
}

fn pairs(p: &[(&str, &[&str])]) -> Pairs {
    p.iter()
        .map(|(s, c)| (s.to_string(), c.iter().map(|c| c.to_string()).collect()))
        .collect()
}

mod arranging;
mod editing;
mod events_toast;
mod listings;
mod moves;
mod queue;
mod races;
mod several;
