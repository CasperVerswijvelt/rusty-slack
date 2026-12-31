//! The Files view's filters, paging, jumps, people and rows, against a fake source and the
//! demo. Paused tokio time, no network.

use slack_api::{
    AuthTest, Conversation, ConversationKind as ConvKind, Counts, Event, File, FileEntry, FilePage,
    FileShare, FilesPage, FilesQuery, GatewayEvent, HistoryPage, Media, MediaError, Message,
    SearchMatch, SearchPage, SearchSort, Team, ThreadCounts, User, UserBoot,
};
use slack_core::*;
use slack_store::{Store, UserRecord};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};
use tokio::sync::{Notify, Semaphore};

mod channel;
mod delete;
mod recent;
mod rows;

/// The call for page 1 without a filter.
const FIRST: &str = "list 1|-|-|-|50";

#[derive(Default)]
struct Shared {
    /// "list page|user|types", "search query|page", "links query|page", "info id".
    calls: Mutex<Vec<String>>,
    /// Pages of `files.list` and of the file search.
    listed: Mutex<Vec<Vec<FileEntry>>>,
    found: Mutex<Vec<Vec<FileEntry>>>,
    /// Pages of the message search.
    matches: Mutex<Vec<Vec<SearchMatch>>>,
    gateway: Mutex<Option<UnboundedReceiver<GatewayEvent>>>,
    info: Mutex<HashMap<String, FileEntry>>,
    /// What any download answers, as plain text.
    media: Mutex<Vec<u8>>,
    /// What `conversations.history` answers, with the gate "history" after it is read.
    history: Mutex<Vec<Message>>,
    /// Calls that fail once with this code, and calls that wait for a permit.
    fail_once: Mutex<HashMap<String, String>>,
    gates: Mutex<HashMap<String, Arc<Semaphore>>>,
}

impl Shared {
    async fn call(&self, call: String) -> slack_api::Result<()> {
        self.calls.lock().unwrap().push(call.clone());
        let gate = self.gates.lock().unwrap().get(&call).cloned();
        if let Some(g) = gate {
            g.acquire().await.unwrap().forget();
        }
        match self.fail_once.lock().unwrap().remove(&call) {
            Some(code) => Err(slack_api::Error::Slack { code }),
            None => Ok(()),
        }
    }

    fn take(&self) -> Vec<String> {
        std::mem::take(&mut self.calls.lock().unwrap())
    }

    fn fail(&self, call: &str) {
        self.refuse(call, "internal_error");
    }

    fn refuse(&self, call: &str, code: &str) {
        self.fail_once
            .lock()
            .unwrap()
            .insert(call.into(), code.into());
    }

    fn gate(&self, call: &str) -> Arc<Semaphore> {
        let g = Arc::new(Semaphore::new(0));
        self.gates.lock().unwrap().insert(call.into(), g.clone());
        g
    }
}

/// A file of mode `mode` and type `filetype`, with no share and no conversation.
fn entry(id: &str, filetype: &str, mode: &str, created: i64) -> FileEntry {
    FileEntry {
        file: File {
            id: id.into(),
            name: Some(format!("{id}.{filetype}")),
            filetype: Some(filetype.into()),
            mode: Some(mode.into()),
            ..Default::default()
        },
        user: Some("U1".into()),
        created: Some(created),
        shares: vec![],
        channels: vec![],
        groups: vec![],
        ims: vec![],
    }
}

fn pdf(id: &str, created: i64) -> FileEntry {
    entry(id, "pdf", "hosted", created)
}

fn share(channel: &str, ts: &str) -> FileShare {
    FileShare {
        channel: channel.into(),
        ts: ts.into(),
        thread_ts: None,
    }
}

fn user(id: &str) -> User {
    User {
        id: id.into(),
        name: id.to_lowercase(),
        ..Default::default()
    }
}

fn conv(id: &str, name: &str) -> Conversation {
    Conversation {
        id: id.into(),
        name: name.into(),
        kind: ConvKind::Channel,
        is_private: false,
        is_archived: false,
        is_member: true,
        is_open: Some(true),
        is_general: None,
        user: None,
        members: vec![],
        latest: None,
        last_read: None,
    }
}

struct Fake(Arc<Shared>);

fn page_of(pages: &Mutex<Vec<Vec<FileEntry>>>, page: u32) -> (Vec<FileEntry>, u32) {
    let pages = pages.lock().unwrap();
    let files = pages.get(page as usize - 1).cloned().unwrap_or_default();
    (files, pages.len() as u32)
}

impl AppSource for Fake {}
impl slack_core::ChannelAdminSource for Fake {}

impl PeopleSource for Fake {}

impl SlackSource for Fake {
    async fn auth_test(&self) -> slack_api::Result<AuthTest> {
        Ok(AuthTest {
            user_id: "U0".into(),
            team_id: "T1".into(),
            team: "Acme".into(),
            url: "https://acme.slack.com/".parse().unwrap(),
            user: None,
        })
    }
    async fn user_boot(&self) -> slack_api::Result<UserBoot> {
        Ok(UserBoot {
            self_user: user("U0"),
            team: Team {
                id: "T1".into(),
                name: "Acme".into(),
                domain: None,
                url: None,
                icon: None,
            },
            channels: vec![conv("C1", "general"), conv("C2", "random")],
            ims: vec![],
            mpims: vec![Conversation {
                kind: ConvKind::Mpim,
                members: vec!["U0".into(), "U1".into(), "U2".into()],
                ..conv("G1", "mpdm-u0--u1--u2-1")
            }],
            is_open: vec!["G1".into()],
            muted: Default::default(),
            channel_sort: None,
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
            threads: ThreadCounts::default(),
        })
    }
    async fn conversation_history(
        &self,
        _: &str,
        _: u32,
        _: Option<&str>,
    ) -> slack_api::Result<HistoryPage> {
        let messages = self.0.history.lock().unwrap().clone();
        let gate = self.0.gates.lock().unwrap().get("history").cloned();
        if let Some(g) = gate {
            g.acquire().await.unwrap().forget();
        }
        Ok(HistoryPage {
            messages,
            has_more: false,
            next_cursor: None,
        })
    }
    async fn history_range(
        &self,
        c: &str,
        _: Option<&str>,
        _: Option<&str>,
        _: bool,
        _: u32,
    ) -> slack_api::Result<HistoryPage> {
        let messages = ["1700000100", "1700000200", "1700000300"].map(|t| Message {
            ts: format!("{t}.000000"),
            user: Some("U1".into()),
            text: c.into(),
            ..Default::default()
        });
        Ok(HistoryPage {
            messages: messages.into(),
            has_more: false,
            next_cursor: None,
        })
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
    async fn user_info(&self, id: &str) -> slack_api::Result<User> {
        Ok(user(id))
    }
    async fn files_list(&self, q: &FilesQuery) -> slack_api::Result<FilesPage> {
        let user = q.user.as_deref().unwrap_or("-");
        let types = q.types.map_or("-", |t| t.id());
        let channel = q.channel.as_deref().unwrap_or("-");
        let call = format!("list {}|{user}|{types}|{channel}|{}", q.page, q.count);
        self.0.call(call).await?;
        let (files, pages) = page_of(&self.0.listed, q.page);
        Ok(FilesPage {
            files,
            page: q.page,
            pages,
            total: 0,
        })
    }
    async fn search_files_sorted(
        &self,
        query: &str,
        page: u32,
        sort: SearchSort,
    ) -> slack_api::Result<FilePage> {
        assert_eq!(sort, SearchSort::Newest);
        self.0.call(format!("search {query}|{page}")).await?;
        let (files, pages) = page_of(&self.0.found, page);
        Ok(FilePage {
            files,
            total: None,
            page,
            has_more: page < pages,
        })
    }
    async fn search_sorted(
        &self,
        query: &str,
        page: u32,
        sort: SearchSort,
    ) -> slack_api::Result<SearchPage> {
        assert_eq!(sort, SearchSort::Newest);
        self.0.call(format!("links {query}|{page}")).await?;
        let pages = self.0.matches.lock().unwrap();
        Ok(SearchPage {
            total: 0,
            page,
            pages: pages.len() as u32,
            matches: pages.get(page as usize - 1).cloned().unwrap_or_default(),
        })
    }
    fn realtime(&self, _: &str) -> Option<Realtime> {
        let rx = self.0.gateway.lock().unwrap().take()?;
        Some(Realtime::from_channel(rx))
    }
    async fn get_media(&self, url: &str, _: usize) -> Result<Media, MediaError> {
        self.0.calls.lock().unwrap().push(format!("get {url}"));
        Ok(Media {
            bytes: self.0.media.lock().unwrap().clone(),
            content_type: Some("text/plain".into()),
        })
    }
    async fn files_info(&self, id: &str) -> slack_api::Result<FileEntry> {
        self.0.call(format!("info {id}")).await?;
        let found = self.0.info.lock().unwrap().get(id).cloned();
        found.ok_or(slack_api::Error::Slack {
            code: "file_not_found".into(),
        })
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
    async fn delete_file(&self, id: &str) -> slack_api::Result<()> {
        self.0.call(format!("delete {id}")).await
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
    async fn search(&self, _: &str, _: u32) -> slack_api::Result<SearchPage> {
        Err(slack_api::Error::Unsupported)
    }
}

struct Run {
    core: Core,
    n: Arc<Notify>,
    s: Arc<Shared>,
}

impl Run {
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

    fn files(&self, cmd: FilesCommand) {
        self.core.send(Command::Files(cmd));
    }

    fn filter(&self, kind: Option<FileKind>, person: Option<&str>, text: &str) {
        self.files(FilesCommand::Filter(filter(kind, person, text)));
    }

    /// Waits until the list shows exactly `ids` and nothing loads.
    async fn shows(&self, ids: &[&str]) -> Arc<ViewState> {
        self.until(|v| {
            let b = &v.files_bar;
            !b.loading && !b.loading_more && shown(v) == ids
        })
        .await
    }

    /// Waits until `call` was made.
    async fn called(&self, call: &str) {
        let made = || self.s.calls.lock().unwrap().iter().any(|c| c == call);
        // A call may come without a publish, so this looks again each virtual millisecond.
        let wait = async {
            while !made() {
                tokio::time::sleep(Duration::from_millis(1)).await;
            }
        };
        let done = tokio::time::timeout(Duration::from_secs(20), wait).await;
        assert!(done.is_ok(), "no call {call}");
    }

    /// Runs every command sent before to its end.
    async fn settle(&self) {
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
}

fn filter(kind: Option<FileKind>, person: Option<&str>, text: &str) -> FilesFilter {
    FilesFilter {
        kind,
        person: person.map(Into::into),
        text: text.into(),
    }
}

fn shown(v: &ViewState) -> Vec<&str> {
    let files = v.view.as_ref().and_then(|d| d.files());
    files
        .unwrap_or_default()
        .iter()
        .map(|f| f.id.as_str())
        .collect()
}

/// A snippet with something to fetch.
fn snippet(id: &str, created: i64) -> FileEntry {
    let mut f = entry(id, "python", "snippet", created);
    f.file.url_private = Some(format!("https://files.slack.com/files-pri/T1-{id}/a.py"));
    f
}

impl Run {
    /// Opens listed file `id` in the large view and waits for its text.
    async fn opens_as_text(&self, id: &str) -> String {
        self.core.send(Command::TextFiles(TextFilesCommand::Open {
            file_id: id.into(),
            message: None,
        }));
        let v = self
            .until(|v| {
                let t = v.text_view.as_ref();
                t.is_some_and(|t| t.file_id == id && t.load != TextLoad::Loading)
            })
            .await;
        let TextLoad::Ready(doc) = &v.text_view.as_ref().unwrap().load else {
            panic!("{id} does not load");
        };
        doc.text().to_string()
    }
}

async fn start_on(s: Shared, people: &[UserRecord]) -> Run {
    let s = Arc::new(s);
    let store = Store::open_in_memory().unwrap();
    store.put_users(people).unwrap();
    let n = Arc::new(Notify::new());
    let notify = n.clone();
    let media = MediaOptions::default();
    let core = Core::start_in_runtime(store, Fake(s.clone()), chrono_tz::UTC, media, move || {
        notify.notify_one()
    });
    let run = Run { core, n, s };
    run.until(|v| v.status == Status::Ready).await;
    run
}

/// The Files view open on `listed` pages, loaded.
async fn open(listed: Vec<Vec<FileEntry>>) -> Run {
    let s = Shared::default();
    *s.listed.lock().unwrap() = listed;
    let r = start_on(s, &[]).await;
    r.core.send(Command::OpenView(ViewKind::Files));
    r.until(|v| v.view.is_some() && !v.files_bar.loading).await;
    r
}

#[tokio::test(start_paused = true)]
async fn type_and_person_ask_files_list_and_the_bar_says_what_is_set() {
    let r = open(vec![vec![pdf("F1", 10)]]).await;
    assert_eq!(r.s.take(), ["list 1|-|-|-|50"]);
    let bar = r.core.view().files_bar.clone();
    assert!(!bar.active);

    r.filter(Some(FileKind::Archives), Some("U1"), "");
    r.called("list 1|U1|zips|-|50").await;
    let v = r.until(|v| !v.files_bar.loading).await;
    let bar = &v.files_bar;
    assert_eq!(bar.kind_label, Some("Archives"));
    assert_eq!(bar.person.as_ref().unwrap().name, "u1");
    assert!(bar.active);

    // Unchanged: nothing is asked again.
    r.s.take();
    r.filter(Some(FileKind::Archives), Some("U1"), "");
    r.settle().await;
    assert_eq!(r.s.take(), Vec::<String>::new());

    r.filter(None, None, "");
    r.called("list 1|-|-|-|50").await;
    assert!(!r.until(|v| !v.files_bar.loading).await.files_bar.active);
}

#[tokio::test(start_paused = true)]
async fn search_text_rests_before_it_is_asked_and_return_asks_at_once() {
    let r = open(vec![vec![pdf("F1", 10)]]).await;
    *r.s.found.lock().unwrap() = vec![vec![pdf("F2", 20)]];
    r.s.take();
    r.filter(None, None, "p");
    r.filter(None, None, "plan");
    let v = r.until(|v| v.files_bar.text == "plan").await;
    // The old rows do not pass for its answer.
    assert!(v.files_bar.loading);
    assert_eq!(v.view.as_ref().unwrap().state, ViewStatus::Loading);
    assert!(shown(&v).is_empty());
    r.shows(&["F2"]).await;
    assert_eq!(r.s.take(), ["search plan|1"]);

    let at = tokio::time::Instant::now();
    r.filter(None, None, "planning");
    r.files(FilesCommand::FilterNow(filter(None, None, "planning")));
    r.called("search planning|1").await;
    // A paused clock: virtual time, so a tight limit cannot flake.
    assert!(at.elapsed() < Duration::from_millis(100));
    r.settle().await;
    assert_eq!(r.s.take(), ["search planning|1"]);

    // The person goes into the query as the search filters write it.
    r.filter(None, Some("U1"), "planning");
    r.called("search planning from:<@U1>|1").await;
}

#[tokio::test(start_paused = true)]
async fn a_changed_filter_drops_the_late_answer() {
    let r = open(vec![vec![pdf("F1", 10)]]).await;
    let gate = r.s.gate("list 1|-|pdfs|-|50");
    r.filter(Some(FileKind::Pdfs), None, "");
    r.called("list 1|-|pdfs|-|50").await;
    *r.s.listed.lock().unwrap() = vec![vec![pdf("F2", 20)]];
    r.filter(Some(FileKind::Images), None, "");
    r.shows(&["F2"]).await;
    *r.s.listed.lock().unwrap() = vec![vec![pdf("F3", 30)]];
    gate.add_permits(1);
    r.settle().await;
    assert_eq!(shown(&r.core.view()), ["F2"]);
}

#[tokio::test(start_paused = true)]
async fn the_next_page_is_appended_once_until_the_last() {
    let r = open(vec![
        vec![pdf("F1", 30), pdf("F2", 20)],
        vec![pdf("F2", 20), pdf("F3", 10)],
    ])
    .await;
    assert!(r.core.view().files_bar.has_more);
    r.s.take();
    let gate = r.s.gate("list 2|-|-|-|50");
    r.files(FilesCommand::LoadMore);
    r.files(FilesCommand::LoadMore);
    r.until(|v| v.files_bar.loading_more).await;
    gate.add_permits(2);
    let v = r.shows(&["F1", "F2", "F3"]).await;
    assert!(!v.files_bar.has_more);
    r.files(FilesCommand::LoadMore);
    r.settle().await;
    assert_eq!(r.s.take(), ["list 2|-|-|-|50"]);
}

/// What followed a deleted file moved up by one: its page is asked again, also while the next
/// one is on its way, and a failure of it waits for a retry.
#[tokio::test(start_paused = true)]
async fn after_a_deleted_file_no_other_is_skipped() {
    let (gw, rx) = unbounded_channel();
    let s = Shared::default();
    *s.gateway.lock().unwrap() = Some(rx);
    let set = |s: &Shared, pages: &[&[(&str, i64)]]| {
        let page = |p: &&[(&str, i64)]| p.iter().map(|f| pdf(f.0, f.1)).collect();
        *s.listed.lock().unwrap() = pages.iter().map(page).collect();
    };
    set(&s, &[&[("F1", 60), ("F2", 50)], &[("F3", 40), ("F4", 30)]]);
    let r = start_on(s, &[]).await;
    gw.send(GatewayEvent::Connected).unwrap();
    let delete = |id: &str| {
        let e = Event::FileDeleted { file_id: id.into() };
        gw.send(GatewayEvent::Event(e)).unwrap();
    };
    r.core.send(Command::OpenView(ViewKind::Files));
    r.shows(&["F1", "F2"]).await;
    delete("F1");
    r.shows(&["F2"]).await;
    set(
        &r.s,
        &[&[("F2", 50), ("F3", 40)], &[("F4", 30), ("F5", 20)], &[]],
    );
    r.s.fail(FIRST);
    r.files(FilesCommand::LoadMore);
    let v = r.until(|v| v.files_bar.more_error.is_some()).await;
    assert_eq!(shown(&v), ["F2"]);
    r.files(FilesCommand::LoadMore);
    r.shows(&["F2", "F3"]).await;

    let second = "list 2|-|-|-|50";
    let gate = r.s.gate(second);
    r.files(FilesCommand::LoadMore);
    r.called(second).await;
    delete("F2");
    r.until(|v| shown(v) == ["F3"]).await;
    gate.add_permits(1);
    r.shows(&["F3", "F4", "F5"]).await;
    r.s.take();
    r.files(FilesCommand::LoadMore);
    r.called(FIRST).await;
}

#[tokio::test(start_paused = true)]
async fn a_failed_page_keeps_the_loaded_ones_and_can_be_asked_again() {
    let r = open(vec![vec![pdf("F1", 30)], vec![pdf("F2", 20)]]).await;
    r.s.fail("list 2|-|-|-|50");
    r.files(FilesCommand::LoadMore);
    let v = r.until(|v| v.files_bar.more_error.is_some()).await;
    assert_eq!(shown(&v), ["F1"]);
    assert_eq!(v.view.as_ref().unwrap().state, ViewStatus::Ready);
    assert!(v.files_bar.has_more);
    r.files(FilesCommand::LoadMore);
    let v = r.shows(&["F1", "F2"]).await;
    assert_eq!(v.files_bar.more_error, None);
}

#[tokio::test(start_paused = true)]
async fn a_failed_filter_does_not_leave_the_rows_of_another() {
    let r = open(vec![vec![pdf("F1", 30)]]).await;
    r.s.fail("list 1|-|images|-|50");
    r.filter(Some(FileKind::Images), None, "");
    let v = r
        .until(|v| matches!(&v.view, Some(d) if matches!(d.state, ViewStatus::Error(_))))
        .await;
    assert!(shown(&v).is_empty());
    // The same filter again retries.
    r.filter(Some(FileKind::Images), None, "");
    r.shows(&["F1"]).await;
}

/// `n` search pages of 20 with `pdfs` PDFs each, the rest images.
fn mixed(n: u32, pdfs: u32) -> Vec<Vec<FileEntry>> {
    (0..n)
        .map(|p| {
            (0..20)
                .map(|i| {
                    let at = i64::from(10_000 - p * 20 - i);
                    let kind = if i < pdfs { "pdf" } else { "png" };
                    entry(&format!("F{p}-{i}"), kind, "hosted", at)
                })
                .collect()
        })
        .collect()
}

fn pages(calls: &[String]) -> Vec<u32> {
    calls
        .iter()
        .filter_map(|c| c.strip_prefix("search a|"))
        .map(|p| p.parse().unwrap())
        .collect()
}

#[tokio::test(start_paused = true)]
async fn text_with_a_type_loads_on_until_20_matches_or_5_pages() {
    let r = open(vec![]).await;
    r.s.take();
    let count = |v: &ViewState| shown(v).len();

    *r.s.found.lock().unwrap() = mixed(9, 8);
    r.filter(Some(FileKind::Pdfs), None, "a");
    let v = r.until(|v| !v.files_bar.loading && count(v) > 0).await;
    assert_eq!(count(&v), 24);
    assert_eq!(pages(&r.s.take()), [1, 2, 3]);
    r.files(FilesCommand::LoadMore);
    r.until(|v| !v.files_bar.loading_more && count(v) == 48)
        .await;
    assert_eq!(pages(&r.s.take()), [4, 5, 6]);

    *r.s.found.lock().unwrap() = mixed(9, 1);
    r.filter(None, None, "");
    r.filter(Some(FileKind::Pdfs), None, "a");
    let v = r.until(|v| !v.files_bar.loading && count(v) == 5).await;
    assert!(v.files_bar.has_more);
    assert_eq!(pages(&r.s.take()), [1, 2, 3, 4, 5]);
}

#[tokio::test(start_paused = true)]
async fn a_file_of_the_files_view_opens_as_text() {
    let r = open(vec![vec![snippet("F1", 10)]]).await;
    *r.s.media.lock().unwrap() = b"print(1)".to_vec();
    assert_eq!(r.opens_as_text("F1").await, "print(1)");
}
