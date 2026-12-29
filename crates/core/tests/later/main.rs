//! Later (D7) and Files (D17): the saved set behind `MessageRow::saved`, the Later view and
//! its writes with rollback, the rereads of stars and saved items, and the Files view with
//! its download. A fake source and a channel-fed gateway; paused tokio time, no network.

use slack_api::{
    AuthTest, ChannelSection, Conversation, ConversationCounts, ConversationKind as ConvKind,
    Counts, Event, FileEntry, FilesPage, GatewayEvent, HistoryPage, MediaError, Message,
    SavedFilter, SavedItem as Api, SavedPage, SavedUpdate, SectionKind as ApiSectionKind,
    SectionsPage, StarsPage, Team, ThreadCounts, User, UserBoot,
};
use slack_core::*;
use slack_store::{Store, WorkspaceRecord};
use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::Notify;
use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};

const ME: &str = "U0";
const T1: &str = "1700000100.000000";
const T2: &str = "1700000200.000000";
const T3: &str = "1700000300.000000";
/// Saved, but not in the loaded history: its body comes from `messages.list`.
const R1: &str = "1700000010.000000";
/// Not in the history either: a `/me` message.
const M1: &str = "1700000020.000000";
const URL: &str = "https://files.slack.com/files-pri/T1-F1/download/report.pdf";

/// A write the fake was sent.
#[derive(Debug, Clone, PartialEq)]
enum Write {
    Add(String, String, Option<i64>),
    Update(String, String, SavedUpdate),
    Delete(String, String),
    Star(String, bool),
}

/// The `message_ids` of one `messages_list` call: (channel, timestamps).
type Ids = Vec<(String, Vec<String>)>;

#[derive(Default)]
struct Shared {
    /// Slack's saved items.
    saved: Mutex<Vec<Api>>,
    writes: Mutex<Vec<Write>>,
    fail_writes: AtomicBool,
    /// Writes are applied, but their answers are lost.
    lose_writes: AtomicBool,
    /// A write waits for `release_write` while set.
    hold_writes: AtomicBool,
    release_write: Notify,
    /// The conversations of `stars.list`, and its reads.
    stars: Mutex<Vec<String>>,
    star_reads: AtomicUsize,
    /// `starred_page` waits for `release_stars` while set.
    hold_stars: AtomicBool,
    release_stars: Notify,
    /// Reads of the whole saved list.
    saved_reads: AtomicUsize,
    /// `saved_list` waits for `release_list` while set.
    hold_list: AtomicBool,
    release_list: Notify,
    fail_list: AtomicBool,
    /// The filter of each read of a list, and the pages read.
    filters: Mutex<Vec<SavedFilter>>,
    pages: AtomicUsize,
    /// Reads with this filter fail.
    fail_filter: Mutex<Option<SavedFilter>>,
    /// Every list has every item, as if Slack did not know the filter.
    ignore_filter: AtomicBool,
    /// Every page has one after it.
    endless: AtomicBool,
    /// What lists answer in place of `saved` while set.
    stale: Mutex<Option<Vec<Api>>>,
    /// The ids of `messages_list` calls.
    lists: Mutex<Vec<Ids>>,
    /// (page, count) of `files_list` calls.
    files_calls: Mutex<Vec<(u32, u32)>>,
    /// Urls `download_media` was asked for.
    downloads: Mutex<Vec<String>>,
}

struct Fake {
    s: Arc<Shared>,
    realtime: Mutex<Option<Realtime>>,
}

fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64
}

fn saved(ts: &str, created: i64, due: Option<i64>, completed: Option<i64>) -> Api {
    Api {
        channel: "C1".into(),
        ts: ts.into(),
        item_type: "message".into(),
        date_created: Some(created),
        date_due: due,
        date_completed: completed,
        is_archived: false,
        state: None,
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

fn body(ts: &str) -> Option<Message> {
    Some(match ts {
        T1 => msg(T1, "U1", "first"),
        T2 => msg(T2, ME, "second"),
        T3 => msg(T3, "U1", "third"),
        R1 => msg(R1, "U2", "older one"),
        M1 => Message {
            subtype: Some("me_message".into()),
            ..msg(M1, "U1", "waves")
        },
        _ => return None,
    })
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

/// A `files.list` entry shared by `user` at `created` in `at` (a channel, else a DM).
fn file(id: &str, name: &str, size: u64, url: &str, user: &str, at: &str) -> FileEntry {
    let file = slack_api::File {
        id: id.into(),
        name: Some(name.into()),
        title: Some(name.into()),
        filetype: name.rsplit('.').next().map(Into::into),
        size: Some(size),
        url_private: Some(url.into()),
        url_private_download: Some(url.into()),
        ..Default::default()
    };
    let (channels, ims) = match at.starts_with('C') {
        true => (vec![at.into()], vec![]),
        false => (vec![], vec![at.into()]),
    };
    let created = Some(1_700_000_000 - 10_000 * i64::from(id != "F1"));
    FileEntry {
        shares: vec![],
        file,
        user: Some(user.into()),
        created,
        channels,
        groups: vec![],
        ims,
    }
}

impl Fake {
    /// Records `w` and applies it to Slack's list, unless writes fail.
    async fn write(&self, w: Write) -> slack_api::Result<()> {
        self.s.writes.lock().unwrap().push(w.clone());
        if self.s.hold_writes.load(Ordering::SeqCst) {
            self.s.release_write.notified().await;
        }
        if self.s.fail_writes.load(Ordering::SeqCst) {
            return Err(slack_api::Error::Slack {
                code: "internal_error".into(),
            });
        }
        let mut list = self.s.saved.lock().unwrap();
        match w {
            Write::Add(_, ts, due) => list.push(saved(&ts, now(), due, None)),
            Write::Delete(_, ts) => list.retain(|i| i.ts != ts),
            Write::Star(c, on) => {
                let mut stars = self.s.stars.lock().unwrap();
                stars.retain(|s| *s != c);
                stars.extend(on.then_some(c));
            }
            Write::Update(_, ts, u) => {
                for i in list.iter_mut().filter(|i| i.ts == ts) {
                    match u {
                        SavedUpdate::Complete => i.date_completed = Some(now()),
                        SavedUpdate::Uncomplete => {
                            i.date_completed = None;
                            i.state = None;
                        }
                        SavedUpdate::Due(d) => i.date_due = d,
                    }
                }
            }
        }
        if self.s.lose_writes.load(Ordering::SeqCst) {
            return Err(slack_api::Error::Status(503));
        }
        Ok(())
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
            "C1" => [T3, T2, T1].into_iter().filter_map(body).collect(),
            _ => vec![],
        };
        Ok(HistoryPage {
            messages,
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
    async fn messages_list(
        &self,
        ids: &[(String, Vec<String>)],
    ) -> slack_api::Result<HashMap<String, Vec<Message>>> {
        self.s.lists.lock().unwrap().push(ids.to_vec());
        Ok(ids
            .iter()
            .map(|(c, ts)| (c.clone(), ts.iter().filter_map(|t| body(t)).collect()))
            .collect())
    }
    async fn channel_sections(&self, _: Option<&str>) -> slack_api::Result<SectionsPage> {
        let sec = |id: &str, kind, next: Option<&str>| ChannelSection {
            id: id.into(),
            name: String::new(),
            kind,
            emoji: String::new(),
            next_id: next.map(Into::into),
            last_updated: None,
            is_redacted: false,
            channel_ids: vec![],
        };
        Ok(SectionsPage {
            sections: vec![
                sec("LST", ApiSectionKind::Stars, Some("LCH")),
                sec("LCH", ApiSectionKind::Channels, Some("LDM")),
                sec("LDM", ApiSectionKind::DirectMessages, None),
            ],
            next_cursor: None,
        })
    }
    async fn starred_page(&self, _: u32) -> slack_api::Result<StarsPage> {
        self.s.star_reads.fetch_add(1, Ordering::SeqCst);
        if self.s.hold_stars.load(Ordering::SeqCst) {
            self.s.release_stars.notified().await;
        }
        if self.s.fail_list.load(Ordering::SeqCst) {
            return Err(slack_api::Error::Slack {
                code: "internal_error".into(),
            });
        }
        Ok(StarsPage {
            channels: self.s.stars.lock().unwrap().clone(),
            next_page: None,
        })
    }
    async fn set_star(&self, channel: &str, starred: bool) -> slack_api::Result<()> {
        self.write(Write::Star(channel.into(), starred)).await
    }
    async fn saved_list(
        &self,
        filter: SavedFilter,
        cursor: Option<&str>,
    ) -> slack_api::Result<SavedPage> {
        self.s.pages.fetch_add(1, Ordering::SeqCst);
        if cursor.is_none() {
            self.s.filters.lock().unwrap().push(filter);
            self.s.saved_reads.fetch_add(1, Ordering::SeqCst);
        }
        if self.s.hold_list.load(Ordering::SeqCst) {
            self.s.release_list.notified().await;
        }
        let fails = *self.s.fail_filter.lock().unwrap() == Some(filter);
        if fails || self.s.fail_list.load(Ordering::SeqCst) {
            return Err(slack_api::Error::Slack {
                code: "internal_error".into(),
            });
        }
        let stale = self.s.stale.lock().unwrap().clone();
        let mut all = stale.unwrap_or_else(|| self.s.saved.lock().unwrap().clone());
        // The in progress list also has completed ones, as with `include_tombstones`.
        if !self.s.ignore_filter.load(Ordering::SeqCst) {
            let done = |i: &Api| i.date_completed.is_some() || i.state.is_some();
            all.retain(|i| match filter {
                SavedFilter::Saved => !i.is_archived,
                SavedFilter::Completed => !i.is_archived && done(i),
                SavedFilter::Archived => i.is_archived,
            });
        }
        let endless = self.s.endless.load(Ordering::SeqCst);
        // Two pages: one item each, then the rest.
        Ok(match cursor {
            None => SavedPage {
                items: all.iter().take(1).cloned().collect(),
                next_cursor: (endless || all.len() > 1).then(|| "p2".into()),
            },
            Some(_) => SavedPage {
                items: all.into_iter().skip(1).collect(),
                next_cursor: endless.then(|| "p3".into()),
            },
        })
    }
    async fn saved_add(&self, channel: &str, ts: &str, due: Option<i64>) -> slack_api::Result<Api> {
        self.write(Write::Add(channel.into(), ts.into(), due))
            .await?;
        Ok(saved(ts, now(), due, None))
    }
    async fn saved_update(
        &self,
        channel: &str,
        ts: &str,
        update: SavedUpdate,
    ) -> slack_api::Result<()> {
        self.write(Write::Update(channel.into(), ts.into(), update))
            .await
    }
    async fn saved_delete(&self, channel: &str, ts: &str) -> slack_api::Result<()> {
        self.write(Write::Delete(channel.into(), ts.into())).await
    }
    async fn files_list(&self, q: &slack_api::FilesQuery) -> slack_api::Result<FilesPage> {
        self.s.files_calls.lock().unwrap().push((q.page, q.count));
        Ok(FilesPage {
            files: vec![
                file("F1", "report.pdf", 1_300_000, URL, "U1", "C1"),
                file("F2", "shot.png", 2048, "https://x/x.png", ME, "D1"),
            ],
            page: 1,
            pages: 1,
            total: 2,
        })
    }
    async fn download_media(
        &self,
        url: &str,
        _: usize,
        _: bool,
        dest: &Path,
    ) -> Result<Option<String>, MediaError> {
        self.s.downloads.lock().unwrap().push(url.into());
        if url != URL {
            return Err(MediaError::Status(404));
        }
        std::fs::write(dest, b"%PDF").unwrap();
        Ok(Some("application/pdf".into()))
    }
    fn realtime(&self, _: &str) -> Option<Realtime> {
        self.realtime.lock().unwrap().take()
    }
}

/// `store` with the workspace in it.
fn named(store: Store) -> Store {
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

    /// Opens C1 and waits for its three messages.
    async fn open_general(&self) -> Arc<ViewState> {
        self.send(Command::OpenChannel("C1".into()));
        self.until(|v| v.selected.as_deref() == Some("C1") && v.messages.len() == 3)
            .await
    }

    /// Shows Later and waits for `n` items, all with their message.
    async fn later(&self, n: usize) -> Arc<ViewState> {
        self.send(Command::OpenView(ViewKind::Later(LaterTab::InProgress)));
        self.until(|v| {
            later(v).is_some_and(|l| l.len() == n && l.iter().all(|i| i.message.is_some()))
                && v.side.as_ref().unwrap().state == ViewStatus::Ready
        })
        .await
    }

    fn writes(&self) -> Vec<Write> {
        self.s.writes.lock().unwrap().clone()
    }

    fn event(&self, e: Event) {
        self.gw.send(GatewayEvent::Event(e)).unwrap();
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

fn later(v: &ViewState) -> Option<&[SavedItem]> {
    v.side.as_ref()?.later()
}

fn files(v: &ViewState) -> Option<&[FileItem]> {
    v.view.as_ref()?.files()
}

/// Whether the loaded row `ts` of the open conversation shows Saved.
fn row_saved(v: &ViewState, ts: &str) -> Option<bool> {
    v.messages.iter().find(|r| r.ts == ts).map(|r| r.saved)
}

fn later_ts(v: &ViewState) -> Vec<String> {
    later(v)
        .unwrap_or_default()
        .iter()
        .map(|i| i.ts.clone())
        .collect()
}

async fn start_with(s: Shared, media: MediaOptions) -> Run {
    start_in(s, media, Store::open_in_memory().unwrap()).await
}

async fn start_in(s: Shared, media: MediaOptions, store: Store) -> Run {
    let (tx, rx) = unbounded_channel();
    let s = Arc::new(s);
    let f = Fake {
        s: s.clone(),
        realtime: Mutex::new(Some(Realtime::from_channel(rx))),
    };
    let n = Arc::new(Notify::new());
    let notify = n.clone();
    let core = Core::start_in_runtime(named(store), f, chrono_tz::UTC, media, move || {
        notify.notify_one()
    });
    let run = Run { core, n, gw: tx, s };
    run.until(|v| v.status == Status::Ready).await;
    run.gw.send(GatewayEvent::Connected).unwrap();
    run.settle().await;
    run
}

async fn start(items: Vec<Api>) -> Run {
    let s = Shared::default();
    *s.saved.lock().unwrap() = items;
    start_with(s, MediaOptions::default()).await
}

mod files;
mod reminders;
mod rereads;
mod saved;
mod tabs;
