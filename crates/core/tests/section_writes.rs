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
    Create(String),
    Rename(String, String, String),
    Delete(String),
    Move { insert: Pairs, remove: Pairs },
    Pref(String, String),
}

struct Fake {
    /// No section list: fallback mode.
    no_sections: bool,
    /// Every write fails.
    fail: Arc<AtomicBool>,
    /// Writes fail with a dead session instead.
    auth_dead: bool,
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
            ims: vec![api_conv("D1", "", ApiKind::Im, Some("U1"))],
            mpims: vec![],
            is_open: vec!["D1".into()],
            muted: Default::default(),
            channel_sort: self.channel_sort.clone(),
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
        Ok(SectionsPage {
            sections: self.sections.clone(),
            next_cursor: None,
        })
    }
    async fn create_section(&self, name: &str) -> slack_api::Result<String> {
        self.write(Call::Create(name.into())).await?;
        Ok("LNEW".into())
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
        auth_dead: false,
        channel_sort: None,
        boots: AtomicUsize::new(0),
        boot_gate: Arc::default(),
        gate: None,
        calls: Arc::default(),
        realtime: Mutex::new(Some(Realtime::from_channel(rx))),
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

/// How many sidebar rows show `id`.
fn shown_count(v: &ViewState, id: &str) -> usize {
    v.sections
        .iter()
        .flat_map(|s| &s.rows)
        .filter(|r| r.id == id)
        .count()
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
    let n = Arc::new(Notify::new());
    let notify = n.clone();
    let calls = f.calls.clone();
    let core = Core::start_in_runtime(
        store(),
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

#[tokio::test(start_paused = true)]
async fn move_to_section_sends_insert_and_remove() {
    let (f, gw) = fake();
    let r = start(f, gw).await;
    assert_eq!(section_of(&r.core.view(), "C2").as_deref(), Some("LPR"));
    r.send(Command::MoveToSection {
        channel: "C2".into(),
        section: "LST".into(),
    });
    let v = r
        .until(|v| section_of(v, "C2").as_deref() == Some("LST"))
        .await;
    assert!(v.sections[0].rows.iter().any(|r| r.id == "C2" && r.starred));
    r.settle().await;
    assert_eq!(
        r.calls(),
        [Call::Move {
            insert: pairs(&[("LST", &["C2"])]),
            remove: pairs(&[("LPR", &["C2"])]),
        }]
    );
    assert_eq!(r.core.view().toast, None);
    // Moving into the section it is already in sends nothing.
    r.send(Command::MoveToSection {
        channel: "C2".into(),
        section: "LST".into(),
    });
    r.settle().await;
    assert_eq!(r.calls().len(), 1);
}

#[tokio::test(start_paused = true)]
async fn star_moves_into_stars_section() {
    let (f, gw) = fake();
    let r = start(f, gw).await;
    // C3 is in no section's list: it shows under Channels.
    assert_eq!(section_of(&r.core.view(), "C3").as_deref(), Some("LCH"));
    r.send(Command::SetStarred {
        channel: "C3".into(),
        starred: true,
    });
    r.until(|v| section_of(v, "C3").as_deref() == Some("LST"))
        .await;
    r.settle().await;
    assert_eq!(
        r.calls(),
        [Call::Move {
            insert: pairs(&[("LST", &["C3"])]),
            remove: pairs(&[("LCH", &["C3"])]),
        }]
    );
}

#[tokio::test(start_paused = true)]
async fn unstar_returns_dm_to_direct_messages() {
    let (f, gw) = fake();
    let r = start(f, gw).await;
    assert_eq!(section_of(&r.core.view(), "D1").as_deref(), Some("LST"));
    r.send(Command::SetStarred {
        channel: "D1".into(),
        starred: false,
    });
    r.until(|v| section_of(v, "D1").as_deref() == Some("LDM"))
        .await;
    r.settle().await;
    assert_eq!(
        r.calls(),
        [Call::Move {
            insert: pairs(&[("LDM", &["D1"])]),
            remove: pairs(&[("LST", &["D1"])]),
        }]
    );
    // Unstarring what is not starred sends nothing.
    r.send(Command::SetStarred {
        channel: "C3".into(),
        starred: false,
    });
    r.settle().await;
    assert_eq!(r.calls().len(), 1);
}

#[tokio::test(start_paused = true)]
async fn failed_move_rolls_back_and_toasts() {
    let (mut f, gw) = fake();
    f.fail.store(true, Ordering::SeqCst);
    let gate = Arc::new(Semaphore::new(0));
    f.gate = Some(gate.clone());
    let r = start(f, gw).await;
    r.send(Command::MoveToSection {
        channel: "C2".into(),
        section: "LST".into(),
    });
    // Optimistic first.
    r.until(|v| section_of(v, "C2").as_deref() == Some("LST"))
        .await;
    gate.add_permits(1);
    let v = r.until(|v| v.toast.is_some()).await;
    assert_eq!(section_of(&v, "C2").as_deref(), Some("LPR"));
    let toast = v.toast.clone().unwrap();
    assert_eq!(toast.text, "Couldn't move #random. Try again.");
    assert_eq!(toast.undo, None);
    assert_eq!(
        v.status,
        Status::Ready,
        "a write failure is no status error"
    );
}

#[tokio::test(start_paused = true)]
async fn create_section_with_channel_moves_it() {
    let (f, gw) = fake();
    let r = start(f, gw).await;
    r.send(Command::CreateSection {
        name: "Later".into(),
        with_channel: Some("C3".into()),
    });
    let v = r
        .until(|v| section_of(v, "C3").as_deref() == Some("LNEW"))
        .await;
    let s = v.sections.iter().find(|s| s.id == "LNEW").unwrap();
    assert_eq!(s.title, "Later");
    assert_eq!(s.kind, SectionKind::Custom);
    assert!(s.can_rename && s.can_delete);
    // After the custom sections; Channels and Direct messages are empty now (hidden).
    assert_eq!(titles(&v), ["Starred", "Projects", "Later"]);
    r.settle().await;
    assert_eq!(
        r.calls(),
        [
            Call::Create("Later".into()),
            Call::Move {
                insert: pairs(&[("LNEW", &["C3"])]),
                remove: pairs(&[("LCH", &["C3"])]),
            }
        ]
    );
    // Slack's echo of the new section changes nothing.
    r.event(Event::SectionUpserted {
        id: "LNEW".into(),
        name: Some("Later".into()),
        emoji: Some(String::new()),
        kind: Some(ApiSectionKind::Standard),
        next_id: Some("LCH".into()),
        last_update: None,
    });
    r.event(Event::SectionChannelsUpserted {
        section: "LNEW".into(),
        channels: vec!["C3".into()],
    });
    r.settle().await;
    let after = r.core.view();
    assert_eq!(after.sections, v.sections);
}

#[tokio::test(start_paused = true)]
async fn rename_section_failure_restores_name() {
    let (mut f, gw) = fake();
    f.fail.store(true, Ordering::SeqCst);
    let gate = Arc::new(Semaphore::new(0));
    f.gate = Some(gate.clone());
    let r = start(f, gw).await;
    r.send(Command::RenameSection {
        id: "LPR".into(),
        name: "Ops".into(),
    });
    r.until(|v| titles(v).contains(&"Ops")).await;
    gate.add_permits(1);
    let v = r.until(|v| v.toast.is_some()).await;
    assert_eq!(titles(&v), ["Starred", "Projects", "Channels"]);
    assert_eq!(
        v.toast.as_ref().unwrap().text,
        "Couldn't rename the section. Try again."
    );
    assert_eq!(
        r.calls(),
        [Call::Rename("LPR".into(), "Ops".into(), "rocket".into())]
    );
}

#[tokio::test(start_paused = true)]
async fn rename_keeps_section_emoji() {
    let (f, gw) = fake();
    let r = start(f, gw).await;
    r.send(Command::RenameSection {
        id: "LPR".into(),
        name: "Ops".into(),
    });
    r.until(|v| titles(v).contains(&"Ops")).await;
    // An emoji set elsewhere arrives by event.
    r.event(Event::SectionUpserted {
        id: "LPR".into(),
        name: None,
        emoji: Some("fire".into()),
        kind: None,
        next_id: None,
        last_update: None,
    });
    r.settle().await;
    r.send(Command::RenameSection {
        id: "LPR".into(),
        name: "Work".into(),
    });
    r.until(|v| titles(v).contains(&"Work")).await;
    r.settle().await;
    assert_eq!(
        r.calls(),
        [
            Call::Rename("LPR".into(), "Ops".into(), "rocket".into()),
            Call::Rename("LPR".into(), "Work".into(), "fire".into()),
        ]
    );
}

#[tokio::test(start_paused = true)]
async fn section_write_with_invalid_auth_signs_out() {
    let (mut f, gw) = fake();
    f.auth_dead = true;
    f.fail.store(true, Ordering::SeqCst);
    let r = start(f, gw).await;
    r.send(Command::DeleteSection { id: "LPR".into() });
    let v = r
        .until(|v| v.status == Status::SignedOut { by_user: false })
        .await;
    assert_eq!(v.toast, None);
}

#[tokio::test(start_paused = true)]
async fn sync_keeps_pending_section() {
    let (mut f, gw) = fake();
    let gate = Arc::new(Semaphore::new(0));
    f.gate = Some(gate.clone());
    let r = start(f, gw).await;
    r.send(Command::CreateSection {
        name: "Later".into(),
        with_channel: Some("C3".into()),
    });
    r.until(|v| titles(v).contains(&"Later")).await;
    // A sync while Slack has not answered the create yet.
    r.send(Command::Refresh);
    tokio::time::sleep(Duration::from_secs(1)).await;
    let v = r.core.view();
    assert_eq!(titles(&v), ["Starred", "Projects", "Later"]);
    gate.add_permits(2);
    r.until(|v| section_of(v, "C3").as_deref() == Some("LNEW"))
        .await;
}

#[tokio::test(start_paused = true)]
async fn boot_sort_does_not_override_newer_set_sort() {
    let (mut f, gw) = fake();
    f.channel_sort = Some("default".into());
    let boot_gate = f.boot_gate.clone();
    let r = start(f, gw).await;
    let gate = Arc::new(Semaphore::new(0));
    *boot_gate.lock().unwrap() = Some(gate.clone());
    // A sync starts and waits in its boot; the user picks a sort meanwhile.
    r.send(Command::Refresh);
    r.settle().await;
    r.send(Command::SetSort(Sort::Recent));
    r.until(|v| v.sort == Sort::Recent).await;
    gate.add_permits(1);
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert_eq!(r.core.view().sort, Sort::Recent);
}

#[tokio::test(start_paused = true)]
async fn delete_section_returns_channels() {
    let (f, gw) = fake();
    let r = start(f, gw).await;
    r.send(Command::DeleteSection { id: "LPR".into() });
    let v = r.until(|v| !v.sections.iter().any(|s| s.id == "LPR")).await;
    assert_eq!(section_of(&v, "C2").as_deref(), Some("LCH"));
    r.settle().await;
    assert_eq!(r.calls(), [Call::Delete("LPR".into())]);
    // Built-in sections are not deleted.
    r.send(Command::DeleteSection { id: "LCH".into() });
    r.send(Command::RenameSection {
        id: "LST".into(),
        name: "Fav".into(),
    });
    r.settle().await;
    assert_eq!(r.calls().len(), 1);
}

#[tokio::test(start_paused = true)]
async fn set_sort_writes_pref() {
    let (f, gw) = fake();
    let r = start(f, gw).await;
    assert_eq!(r.core.view().sort, Sort::Alphabetical);
    r.send(Command::SetSort(Sort::Recent));
    r.until(|v| v.sort == Sort::Recent).await;
    r.settle().await;
    assert_eq!(
        r.calls(),
        [Call::Pref("channel_sort".into(), "recent".into())]
    );
    // Slack's pref_change echo agrees.
    r.event(Event::PrefChange {
        name: "channel_sort".into(),
        value: serde_json::json!("recent"),
    });
    r.settle().await;
    assert_eq!(r.core.view().sort, Sort::Recent);
}

#[tokio::test(start_paused = true)]
async fn collapse_all_and_expand_all() {
    let (f, gw) = fake();
    let r = start(f, gw).await;
    r.send(Command::SetCollapsed {
        section: "LPR".into(),
        collapsed: true,
    });
    let v = r
        .until(|v| v.sections.iter().any(|s| s.id == "LPR" && s.collapsed))
        .await;
    assert_eq!(v.sections.iter().filter(|s| s.collapsed).count(), 1);
    r.send(Command::SetAllCollapsed(true));
    r.until(|v| v.sections.iter().all(|s| s.collapsed)).await;
    r.send(Command::SetAllCollapsed(false));
    r.until(|v| v.sections.iter().all(|s| !s.collapsed)).await;
    r.settle().await;
    assert!(r.calls().is_empty(), "collapse is local only");
}

#[tokio::test(start_paused = true)]
async fn fallback_ignores_section_writes() {
    let (mut f, gw) = fake();
    f.no_sections = true;
    let r = start(f, gw).await;
    let before = r.core.view();
    assert!(!before.sections_editable);
    r.send(Command::MoveToSection {
        channel: "C2".into(),
        section: "channels".into(),
    });
    r.send(Command::SetStarred {
        channel: "C2".into(),
        starred: true,
    });
    r.send(Command::CreateSection {
        name: "X".into(),
        with_channel: None,
    });
    r.send(Command::RenameSection {
        id: "channels".into(),
        name: "X".into(),
    });
    r.send(Command::DeleteSection {
        id: "channels".into(),
    });
    r.settle().await;
    assert!(r.calls().is_empty());
    assert_eq!(r.core.view().sections, before.sections);
}

#[tokio::test(start_paused = true)]
async fn toast_clears_after_timeout() {
    let (f, gw) = fake();
    let fail = f.fail.clone();
    fail.store(true, Ordering::SeqCst);
    let r = start(f, gw).await;
    r.send(Command::RenameSection {
        id: "LPR".into(),
        name: "Ops".into(),
    });
    let first = r.until(|v| v.toast.is_some()).await.toast.clone().unwrap();
    tokio::time::sleep(Duration::from_secs(3)).await;
    // A newer toast replaces the older one, and keeps its own 5 s.
    r.send(Command::SetStarred {
        channel: "C3".into(),
        starred: true,
    });
    let v = r
        .until(|v| v.toast.as_ref().is_some_and(|t| t.seq != first.seq))
        .await;
    assert_eq!(
        v.toast.as_ref().unwrap().text,
        "Couldn't star #design. Try again."
    );
    tokio::time::sleep(Duration::from_millis(2500)).await;
    assert!(r.core.view().toast.is_some(), "the older timer leaves it");
    tokio::time::sleep(Duration::from_millis(2600)).await;
    assert_eq!(r.core.view().toast, None);
}

#[tokio::test(start_paused = true)]
async fn section_event_upsert_renames() {
    // Direct messages is empty throughout (D1 is starred): hidden.
    let (f, gw) = fake();
    let r = start(f, gw).await;
    r.event(Event::SectionUpserted {
        id: "LPR".into(),
        name: Some("Ops".into()),
        emoji: None,
        kind: None,
        next_id: None,
        last_update: None,
    });
    let v = r.until(|v| titles(v).contains(&"Ops")).await;
    assert_eq!(titles(&v), ["Starred", "Ops", "Channels"]);
    // A new section lands before the one it points to.
    r.event(Event::SectionUpserted {
        id: "LX".into(),
        name: Some("Team".into()),
        emoji: Some(String::new()),
        kind: Some(ApiSectionKind::Standard),
        next_id: Some("LPR".into()),
        last_update: None,
    });
    let v = r.until(|v| titles(v).contains(&"Team")).await;
    assert_eq!(titles(&v), ["Starred", "Team", "Ops", "Channels"]);
}

#[tokio::test(start_paused = true)]
async fn section_event_deleted_returns_channels() {
    let (f, gw) = fake();
    let r = start(f, gw).await;
    r.event(Event::SectionDeleted { id: "LPR".into() });
    let v = r.until(|v| !v.sections.iter().any(|s| s.id == "LPR")).await;
    assert_eq!(section_of(&v, "C2").as_deref(), Some("LCH"));
    assert_eq!(titles(&v), ["Starred", "Channels"]);
}

#[tokio::test(start_paused = true)]
async fn section_channels_event_moves_channel() {
    let (f, gw) = fake();
    let r = start(f, gw).await;
    r.event(Event::SectionChannelsUpserted {
        section: "LPR".into(),
        channels: vec!["C1".into()],
    });
    r.until(|v| section_of(v, "C1").as_deref() == Some("LPR"))
        .await;
    r.event(Event::SectionChannelsRemoved {
        section: "LST".into(),
        channels: vec!["D1".into()],
    });
    let v = r
        .until(|v| section_of(v, "D1").as_deref() == Some("LDM"))
        .await;
    // Starred is empty now: a built-in without rows is hidden.
    assert_eq!(titles(&v), ["Projects", "Channels", "Direct messages"]);
}

#[tokio::test(start_paused = true)]
async fn demo_has_starred_and_projects_sections() {
    let core = Core::start_demo_in_runtime(false, DemoWorkspace::Main, chrono_tz::UTC, || {});
    tokio::time::sleep(Duration::from_millis(50)).await;
    let v = core.view();
    assert!(v.sections_editable);
    assert_eq!(titles(&v)[..2], ["Starred", "Projects"]);
    let starred = &v.sections[0];
    let kinds: Vec<_> = starred.rows.iter().map(|r| r.kind).collect();
    assert_eq!(
        kinds
            .iter()
            .filter(|k| matches!(k, ChannelKind::Channel | ChannelKind::PrivateChannel))
            .count(),
        2
    );
    assert_eq!(kinds.iter().filter(|k| **k == ChannelKind::Im).count(), 1);
    assert_eq!(v.sections[1].rows.len(), 3);
    assert_eq!(v.sections[1].kind, SectionKind::Custom);
    // Demo writes work in memory.
    core.send(Command::RenameSection {
        id: v.sections[1].id.clone(),
        name: "Work".into(),
    });
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(core.view().sections[1].title, "Work");
    assert_eq!(core.view().toast, None);

    let core = Core::start_demo_in_runtime(false, DemoWorkspace::Second, chrono_tz::UTC, || {});
    tokio::time::sleep(Duration::from_millis(50)).await;
    let v = core.view();
    assert_eq!(titles(&v), ["Starred", "Channels", "Direct messages"]);
    assert_eq!(v.sections[0].rows.len(), 1);
}

#[tokio::test(start_paused = true)]
async fn move_removes_channel_from_every_listing_section() {
    let (mut f, gw) = fake();
    two_listings(&mut f);
    f.fail.store(true, Ordering::SeqCst);
    let fail = f.fail.clone();
    let r = start(f, gw).await;
    assert_eq!(section_of(&r.core.view(), "C2").as_deref(), Some("LPR"));
    // A refused move puts both listings back.
    r.send(Command::MoveToSection {
        channel: "C2".into(),
        section: "LLA".into(),
    });
    let v = r.until(|v| v.toast.is_some()).await;
    assert_eq!(section_of(&v, "C2").as_deref(), Some("LPR"));
    fail.store(false, Ordering::SeqCst);
    r.send(Command::MoveToSection {
        channel: "C2".into(),
        section: "LLA".into(),
    });
    let v = r
        .until(|v| section_of(v, "C2").as_deref() == Some("LLA"))
        .await;
    assert_eq!(shown_count(&v, "C2"), 1);
    r.settle().await;
    let both = Call::Move {
        insert: pairs(&[("LLA", &["C2"])]),
        remove: pairs(&[("LPR", &["C2"]), ("LTM", &["C2"])]),
    };
    assert_eq!(r.calls(), [both.clone(), both]);
}

#[tokio::test(start_paused = true)]
async fn star_removes_channel_from_every_listing_section() {
    let (mut f, gw) = fake();
    two_listings(&mut f);
    let r = start(f, gw).await;
    r.send(Command::SetStarred {
        channel: "C2".into(),
        starred: true,
    });
    let v = r
        .until(|v| section_of(v, "C2").as_deref() == Some("LST"))
        .await;
    assert_eq!(shown_count(&v, "C2"), 1);
    r.settle().await;
    assert_eq!(
        r.calls(),
        [Call::Move {
            insert: pairs(&[("LST", &["C2"])]),
            remove: pairs(&[("LPR", &["C2"]), ("LTM", &["C2"])]),
        }]
    );
}

#[tokio::test(start_paused = true)]
async fn move_to_shown_section_removes_other_listing() {
    let (mut f, gw) = fake();
    two_listings(&mut f);
    let r = start(f, gw).await;
    // C2 shows in Projects, Team lists it too.
    r.send(Command::MoveToSection {
        channel: "C2".into(),
        section: "LPR".into(),
    });
    r.settle().await;
    assert_eq!(
        r.calls(),
        [Call::Move {
            insert: pairs(&[("LPR", &["C2"])]),
            remove: pairs(&[("LTM", &["C2"])]),
        }]
    );
    assert_eq!(section_of(&r.core.view(), "C2").as_deref(), Some("LPR"));
    // Listed only there now: a second move sends nothing.
    r.send(Command::MoveToSection {
        channel: "C2".into(),
        section: "LPR".into(),
    });
    r.settle().await;
    assert_eq!(r.calls().len(), 1);
}
