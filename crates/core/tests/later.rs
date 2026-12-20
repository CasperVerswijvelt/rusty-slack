//! Later (D7) and Files (D17): the saved set behind `MessageRow::saved`, the Later view and
//! its writes with rollback, live `saved_*` events, and the Files view with its download. A
//! fake source and a channel-fed gateway; paused tokio time, no network.

use slack_api::{
    AuthTest, Conversation, ConversationCounts, ConversationKind as ConvKind, Counts, Event,
    FileEntry, FilesPage, GatewayEvent, HistoryPage, MediaError, Message, SavedItem as Api,
    SavedPage, SavedRef, SavedUpdate, Team, ThreadCounts, User, UserBoot,
};
use slack_core::*;
use slack_store::{Store, WorkspaceRecord};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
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
const URL: &str = "https://files.slack.com/files-pri/T1-F1/download/report.pdf";

/// A write the fake was sent.
#[derive(Debug, Clone, PartialEq)]
enum Write {
    Add(String, String, Option<i64>),
    Update(String, String, SavedUpdate),
    Delete(String, String),
}

/// The `message_ids` of one `messages_list` call: (channel, timestamps).
type Ids = Vec<(String, Vec<String>)>;

#[derive(Default)]
struct Shared {
    /// Slack's saved items.
    saved: Mutex<Vec<Api>>,
    writes: Mutex<Vec<Write>>,
    fail_writes: AtomicBool,
    /// `saved_list` waits for `release_list` while set.
    hold_list: AtomicBool,
    release_list: Notify,
    fail_list: AtomicBool,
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
    fn write(&self, w: Write) -> slack_api::Result<()> {
        self.s.writes.lock().unwrap().push(w.clone());
        if self.s.fail_writes.load(Ordering::SeqCst) {
            return Err(slack_api::Error::Slack {
                code: "internal_error".into(),
            });
        }
        let mut list = self.s.saved.lock().unwrap();
        match w {
            Write::Add(_, ts, due) => list.push(saved(&ts, now(), due, None)),
            Write::Delete(_, ts) => list.retain(|i| i.ts != ts),
            Write::Update(_, ts, u) => {
                for i in list.iter_mut().filter(|i| i.ts == ts) {
                    match u {
                        SavedUpdate::Complete => i.date_completed = Some(now()),
                        SavedUpdate::Uncomplete => i.date_completed = None,
                        SavedUpdate::Due(d) => i.date_due = d,
                    }
                }
            }
        }
        Ok(())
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
    async fn saved_list(&self, cursor: Option<&str>) -> slack_api::Result<SavedPage> {
        if self.s.hold_list.load(Ordering::SeqCst) {
            self.s.release_list.notified().await;
        }
        if self.s.fail_list.load(Ordering::SeqCst) {
            return Err(slack_api::Error::Slack {
                code: "internal_error".into(),
            });
        }
        // Two pages: one item each, then the rest.
        let all = self.s.saved.lock().unwrap().clone();
        Ok(match cursor {
            None => SavedPage {
                items: all.iter().take(1).cloned().collect(),
                next_cursor: (all.len() > 1).then(|| "p2".into()),
            },
            Some(_) => SavedPage {
                items: all.into_iter().skip(1).collect(),
                next_cursor: None,
            },
        })
    }
    async fn saved_add(&self, channel: &str, ts: &str, due: Option<i64>) -> slack_api::Result<Api> {
        self.write(Write::Add(channel.into(), ts.into(), due))?;
        Ok(saved(ts, now(), due, None))
    }
    async fn saved_update(
        &self,
        channel: &str,
        ts: &str,
        update: SavedUpdate,
    ) -> slack_api::Result<()> {
        self.write(Write::Update(channel.into(), ts.into(), update))
    }
    async fn saved_delete(&self, channel: &str, ts: &str) -> slack_api::Result<()> {
        self.write(Write::Delete(channel.into(), ts.into()))
    }
    async fn files_list(&self, page: u32, count: u32) -> slack_api::Result<FilesPage> {
        self.s.files_calls.lock().unwrap().push((page, count));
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

    /// Opens C1 and waits for its three messages.
    async fn open_general(&self) -> Arc<ViewState> {
        self.send(Command::OpenChannel("C1".into()));
        self.until(|v| v.selected.as_deref() == Some("C1") && v.messages.len() == 3)
            .await
    }

    /// Shows Later and waits for `n` items, all with their message.
    async fn later(&self, n: usize) -> Arc<ViewState> {
        self.send(Command::OpenView(ViewKind::Later));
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
    let (tx, rx) = unbounded_channel();
    let s = Arc::new(s);
    let f = Fake {
        s: s.clone(),
        realtime: Mutex::new(Some(Realtime::from_channel(rx))),
    };
    let n = Arc::new(Notify::new());
    let notify = n.clone();
    let core = Core::start_in_runtime(store(), f, chrono_tz::UTC, media, move || {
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

#[tokio::test(start_paused = true)]
async fn saved_set_loaded_flag_follows_the_load() {
    let s = Shared::default();
    s.hold_list.store(true, Ordering::SeqCst);
    *s.saved.lock().unwrap() = vec![saved(T1, now(), None, None)];
    let r = start_with(s, MediaOptions::default()).await;
    assert!(!r.core.view().saved_loaded);
    r.s.release_list.notify_one();
    r.until(|v| v.saved_loaded).await;

    let s = Shared::default();
    s.fail_list.store(true, Ordering::SeqCst);
    let r = start_with(s, MediaOptions::default()).await;
    r.until(|v| v.saved_loaded).await;
}

/// A list answer that crossed a local write is stale and asks again: not the end of the load.
#[tokio::test(start_paused = true)]
async fn stale_saved_answer_does_not_set_loaded() {
    let s = Shared::default();
    s.hold_list.store(true, Ordering::SeqCst);
    let r = start_with(s, MediaOptions::default()).await;
    r.open_general().await;
    r.send(Command::SaveMessage {
        channel: "C1".into(),
        ts: T1.into(),
    });
    r.until(|v| row_saved(v, T1) == Some(true)).await;
    r.s.release_list.notify_one();
    r.settle().await;
    assert!(!r.core.view().saved_loaded);
    r.s.release_list.notify_one();
    r.until(|v| v.saved_loaded).await;
}

#[tokio::test(start_paused = true)]
async fn save_marks_row_saved_and_toasts() {
    let r = start(vec![]).await;
    let v = r.open_general().await;
    assert_eq!(row_saved(&v, T1), Some(false));
    r.send(Command::SaveMessage {
        channel: "C1".into(),
        ts: T1.into(),
    });
    let v = r
        .until(|v| row_saved(v, T1) == Some(true) && v.toast.is_some())
        .await;
    assert_eq!(v.toast.as_ref().unwrap().text, "Saved for later");
    r.settle().await;
    assert_eq!(r.writes(), [Write::Add("C1".into(), T1.into(), None)]);
    let v = r.later(1).await;
    let item = &later(&v).unwrap()[0];
    assert_eq!((item.channel.as_str(), item.ts.as_str()), ("C1", T1));
    assert_eq!(item.title, "#general");
    assert_eq!(item.message.as_ref().unwrap().author, "u1");
    assert_eq!(item.preview, "first");
    assert!(item.message.as_ref().unwrap().saved);
    assert_eq!((item.due, item.due_label.as_deref()), (None, None));
    assert!(!item.overdue && !item.completed);
}

#[tokio::test(start_paused = true)]
async fn save_failure_rolls_back() {
    let r = start(vec![]).await;
    r.s.fail_writes.store(true, Ordering::SeqCst);
    r.open_general().await;
    r.send(Command::SaveMessage {
        channel: "C1".into(),
        ts: T1.into(),
    });
    let v = r
        .until(|v| {
            v.toast
                .as_ref()
                .is_some_and(|t| t.text == "Could not save the message.")
        })
        .await;
    assert_eq!(row_saved(&v, T1), Some(false));
    let v = r.later(0).await;
    assert!(later(&v).unwrap().is_empty());
}

#[tokio::test(start_paused = true)]
async fn unsave_clears_row() {
    let r = start(vec![saved(T3, 100, None, None), saved(T1, 50, None, None)]).await;
    r.open_general().await;
    // The saved set loads after the first sync, every page.
    r.until(|v| row_saved(v, T3) == Some(true) && row_saved(v, T1) == Some(true))
        .await;
    r.send(Command::UnsaveMessage {
        channel: "C1".into(),
        ts: T3.into(),
    });
    r.until(|v| row_saved(v, T3) == Some(false)).await;
    r.settle().await;
    assert_eq!(r.writes(), [Write::Delete("C1".into(), T3.into())]);
    // A failed unsave puts it back.
    r.s.fail_writes.store(true, Ordering::SeqCst);
    r.send(Command::UnsaveMessage {
        channel: "C1".into(),
        ts: T1.into(),
    });
    let v = r.until(|v| v.toast.is_some()).await;
    assert_eq!(row_saved(&v, T1), Some(true));
    r.send(Command::OpenView(ViewKind::Later));
    r.until(|v| later_ts(v) == [T1]).await;
}

#[tokio::test(start_paused = true)]
async fn later_order_due_first_then_newest() {
    let t = now();
    let r = start(vec![
        saved(T1, 10, None, None),
        saved(T2, 20, None, None),
        saved(T3, 5, Some(t + 7200), None),
        saved(R1, 1, Some(t + 3600), None),
        // Completed: not in the open list.
        saved("1700000020.000000", 30, None, Some(t - 60)),
    ])
    .await;
    let v = r.later(4).await;
    assert_eq!(later_ts(&v), [R1, T3, T2, T1]);
    // R1 is not loaded anywhere: its body came from messages.list.
    let lists = r.s.lists.lock().unwrap().clone();
    assert!(
        lists
            .iter()
            .flatten()
            .any(|(c, ts)| c == "C1" && ts.iter().any(|t| t == R1)),
        "{lists:?}"
    );
    assert_eq!(later(&v).unwrap()[0].message.as_ref().unwrap().author, "u2");
}

#[tokio::test(start_paused = true)]
async fn set_due_updates_label() {
    let r = start(vec![saved(T1, 10, None, None)]).await;
    r.later(1).await;
    let t = now();
    let due = t + 3 * 3600 + 600;
    r.send(Command::SetDue {
        channel: "C1".into(),
        ts: T1.into(),
        due: Some(due),
    });
    let v = r
        .until(|v| later(v).is_some_and(|l| l[0].due == Some(due)))
        .await;
    let item = &later(&v).unwrap()[0];
    assert_eq!(
        item.due_label.as_deref(),
        Some(due_label(t, due, chrono_tz::UTC).as_str())
    );
    assert!(!item.overdue);
    let past = t - 2 * 3600 - 30;
    r.send(Command::SetDue {
        channel: "C1".into(),
        ts: T1.into(),
        due: Some(past),
    });
    let v = r
        .until(|v| later(v).is_some_and(|l| l[0].due == Some(past)))
        .await;
    let item = &later(&v).unwrap()[0];
    assert_eq!(item.due_label.as_deref(), Some("Overdue by 2 hours"));
    assert!(item.overdue);
    // Cleared.
    r.send(Command::SetDue {
        channel: "C1".into(),
        ts: T1.into(),
        due: None,
    });
    r.until(|v| later(v).is_some_and(|l| l[0].due.is_none() && l[0].due_label.is_none()))
        .await;
    r.settle().await;
    let updates: Vec<_> = r
        .writes()
        .into_iter()
        .map(|w| match w {
            Write::Update(_, _, SavedUpdate::Due(d)) => d,
            w => panic!("{w:?}"),
        })
        .collect();
    assert_eq!(updates, [Some(due), Some(past), None]);
    // A failure puts the old time back.
    r.s.fail_writes.store(true, Ordering::SeqCst);
    r.send(Command::SetDue {
        channel: "C1".into(),
        ts: T1.into(),
        due: Some(due),
    });
    let v = r.until(|v| v.toast.is_some()).await;
    assert_eq!(later(&v).unwrap()[0].due, None);
}

#[tokio::test(start_paused = true)]
async fn complete_removes_and_undo_restores() {
    let r = start(vec![saved(T1, 10, None, None), saved(T2, 20, None, None)]).await;
    r.later(2).await;
    r.send(Command::CompleteSaved {
        channel: "C1".into(),
        ts: T1.into(),
    });
    let v = r.until(|v| later_ts(v) == [T2] && v.toast.is_some()).await;
    let undo = v.toast.as_ref().unwrap().undo.clone().unwrap();
    assert_eq!(
        undo,
        Command::UncompleteSaved {
            channel: "C1".into(),
            ts: T1.into()
        }
    );
    r.settle().await;
    r.send(undo);
    r.until(|v| later_ts(v) == [T2, T1]).await;
    r.settle().await;
    assert_eq!(
        r.writes(),
        [
            Write::Update("C1".into(), T1.into(), SavedUpdate::Complete),
            Write::Update("C1".into(), T1.into(), SavedUpdate::Uncomplete),
        ]
    );
}

#[tokio::test(start_paused = true)]
async fn saved_event_from_other_device_updates_row() {
    let r = start(vec![]).await;
    r.open_general().await;
    let item = |done: Option<i64>| SavedRef {
        channel: Some("C1".into()),
        ts: Some(T1.into()),
        date_due: None,
        date_completed: done,
    };
    r.event(Event::SavedAdded(item(None)));
    r.until(|v| row_saved(v, T1) == Some(true)).await;
    // Slack has it now: opening Later lists it.
    r.s.saved.lock().unwrap().push(saved(T1, now(), None, None));
    // Our own echo changes nothing.
    r.event(Event::SavedAdded(item(None)));
    r.settle().await;
    assert_eq!(row_saved(&r.core.view(), T1), Some(true));
    r.later(1).await;
    r.event(Event::SavedUpdated(item(Some(now()))));
    r.until(|v| later_ts(v).is_empty()).await;
    r.event(Event::SavedUpdated(item(None)));
    r.until(|v| later_ts(v) == [T1]).await;
    r.event(Event::SavedDeleted(item(None)));
    r.until(|v| later_ts(v).is_empty()).await;
    r.send(Command::OpenView(ViewKind::Home));
    r.until(|v| row_saved(v, T1) == Some(false)).await;
    assert!(r.writes().is_empty());
}

#[tokio::test(start_paused = true)]
async fn later_body_survives_switching_conversation() {
    let r = start(vec![saved(T2, 10, None, None)]).await;
    r.open_general().await;
    r.later(1).await;
    // The body came from the open conversation; another one opens.
    r.send(Command::OpenChannel("D1".into()));
    r.until(|v| v.selected.as_deref() == Some("D1")).await;
    // A user change builds the list again.
    let mut u1 = user("U1");
    u1.real_name = Some("Ann".into());
    r.event(Event::UserChange(u1));
    r.settle().await;
    let v = r.core.view();
    let item = &later(&v).unwrap()[0];
    assert_eq!(item.preview, "second");
}

#[tokio::test(start_paused = true)]
async fn open_saved_item_jumps() {
    let r = start(vec![saved(T2, 10, None, None)]).await;
    r.later(1).await;
    r.send(Command::OpenSavedItem {
        channel: "C1".into(),
        ts: T2.into(),
    });
    let v = r.until(|v| v.selected.as_deref() == Some("C1")).await;
    assert_eq!(v.highlight, Some(("C1".into(), T2.into())));
    // The list stays beside the conversation (D21).
    assert!(later(&v).is_some());
    assert_eq!(row_saved(&v, T2), Some(true));
}

#[tokio::test(start_paused = true)]
async fn files_view_rows() {
    let r = start(vec![]).await;
    r.send(Command::OpenView(ViewKind::Files));
    let v = r
        .until(|v| {
            files(v).is_some_and(|f| f.len() == 2)
                && v.view.as_ref().unwrap().state == ViewStatus::Ready
        })
        .await;
    let f = files(&v).unwrap();
    assert_eq!(f[0].id, "F1");
    assert_eq!(f[0].name, "report.pdf");
    assert_eq!(f[0].kind_label, "PDF");
    assert_eq!(f[0].size_label, "1.2 MB");
    assert_eq!(f[0].sharer, "u1");
    assert_eq!(f[0].title, "#general");
    assert_eq!(f[0].date_label, "Nov 14th at 22:13");
    assert_eq!(f[1].kind_label, "PNG");
    assert_eq!(f[1].sharer, "u0");
    assert_eq!(f[1].title, "u1");
    assert_eq!(*r.s.files_calls.lock().unwrap(), [(1, 50)]);
}

#[tokio::test(start_paused = true)]
async fn download_view_file_uses_view_record() {
    let dir: PathBuf =
        std::env::temp_dir().join(format!("slack-core-later-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let r = start_with(
        Shared::default(),
        MediaOptions {
            downloads_dir: Some(dir.clone()),
            ..MediaOptions::default()
        },
    )
    .await;
    // Not in any view yet: nothing to download.
    r.send(Command::DownloadViewFile { id: "F1".into() });
    r.until(|v| v.downloads.get("F1") == Some(&DownloadState::Failed))
        .await;
    r.send(Command::OpenView(ViewKind::Files));
    r.until(|v| files(v).is_some_and(|f| f.len() == 2)).await;
    r.send(Command::DownloadViewFile { id: "F1".into() });
    r.until(|v| v.downloads.get("F1") == Some(&DownloadState::Done))
        .await;
    assert_eq!(*r.s.downloads.lock().unwrap(), [URL]);
    assert_eq!(std::fs::read(dir.join("report.pdf")).unwrap(), b"%PDF");
    let _ = std::fs::remove_dir_all(&dir);
}
