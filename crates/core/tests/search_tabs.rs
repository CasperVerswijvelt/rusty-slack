//! The search tabs: messages, files, channels and people of one query, each with its own rows,
//! page and error. A fake source and paused tokio time, no network.

use slack_api::{
    AuthTest, ChannelInfo, ChannelsPage, Conversation, ConversationKind as ConvKind, Counts, File,
    FileEntry, FilePage, HistoryPage, MediaError, Message, PeoplePage, SearchMatch, SearchPage,
    Team, User, UserBoot,
};
use slack_core::*;
use slack_store::Store;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::{Notify, Semaphore};

const URL: &str = "https://files.slack.com/files-pri/T1-F1/plan.pdf";

#[derive(Default)]
struct Shared {
    /// Every search and channel list call, as "tab query|page" or "list".
    calls: Mutex<Vec<String>>,
    /// Calls that fail once.
    fail_once: Mutex<HashSet<String>>,
    /// Calls that wait for a permit.
    gates: Mutex<HashMap<String, Arc<Semaphore>>>,
    downloads: Mutex<Vec<String>>,
    /// What the boot calls C1; "general" when unset, as the channel list always does.
    c1_name: Mutex<Option<String>>,
}

impl Shared {
    async fn call(&self, call: String) -> slack_api::Result<()> {
        self.calls.lock().unwrap().push(call.clone());
        let gate = self.gates.lock().unwrap().get(&call).cloned();
        if let Some(g) = gate {
            g.acquire().await.unwrap().forget();
        }
        if self.fail_once.lock().unwrap().remove(&call) {
            return Err(slack("internal_error"));
        }
        Ok(())
    }

    /// The calls since the last take.
    fn take(&self) -> Vec<String> {
        std::mem::take(&mut self.calls.lock().unwrap())
    }

    fn fail(&self, call: &str) {
        self.fail_once.lock().unwrap().insert(call.into());
    }

    fn gate(&self, call: &str) -> Arc<Semaphore> {
        let g = Arc::new(Semaphore::new(0));
        self.gates.lock().unwrap().insert(call.into(), g.clone());
        g
    }
}

fn slack(code: &str) -> slack_api::Error {
    slack_api::Error::Slack { code: code.into() }
}

fn user(id: &str, name: &str) -> User {
    User {
        id: id.into(),
        name: name.to_lowercase(),
        real_name: Some(format!("{name} Real")),
        display_name: Some(name.into()),
        title: Some("Engineer".into()),
        ..Default::default()
    }
}

fn info(id: &str, name: &str) -> ChannelInfo {
    ChannelInfo {
        id: id.into(),
        name: name.into(),
        is_private: false,
        is_archived: false,
        is_member: false,
        num_members: Some(3),
        topic: None,
        purpose: None,
        created: None,
    }
}

fn conv(id: &str, name: &str, is_private: bool) -> Conversation {
    Conversation {
        id: id.into(),
        name: name.into(),
        kind: ConvKind::Channel,
        is_private,
        is_archived: false,
        is_member: true,
        is_open: None,
        is_general: None,
        user: None,
        members: vec![],
        latest: None,
        last_read: None,
    }
}

fn no_history() -> HistoryPage {
    HistoryPage {
        messages: vec![],
        has_more: false,
        next_cursor: None,
    }
}

struct Fake(Arc<Shared>);

impl SlackSource for Fake {
    async fn auth_test(&self) -> slack_api::Result<AuthTest> {
        Ok(AuthTest {
            user_id: "U0".into(),
            team_id: "T1".into(),
            team: "Acme".into(),
            url: "https://acme.slack.com/".parse().unwrap(),
            user: Some("me".into()),
        })
    }
    async fn user_boot(&self) -> slack_api::Result<UserBoot> {
        let c1 = self.0.c1_name.lock().unwrap().clone();
        Ok(UserBoot {
            self_user: user("U0", "Me"),
            team: Team {
                id: "T1".into(),
                name: "Acme".into(),
                domain: None,
                url: None,
                icon: None,
            },
            channels: vec![
                conv("C1", c1.as_deref().unwrap_or("general"), false),
                conv("C2", "plan-secret", true),
            ],
            ims: vec![],
            mpims: vec![],
            is_open: vec![],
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
            threads: Default::default(),
        })
    }
    async fn conversation_history(
        &self,
        _: &str,
        _: u32,
        _: Option<&str>,
    ) -> slack_api::Result<HistoryPage> {
        Ok(no_history())
    }
    async fn history_range(
        &self,
        _: &str,
        _: Option<&str>,
        _: Option<&str>,
        _: bool,
        _: u32,
    ) -> slack_api::Result<HistoryPage> {
        Ok(no_history())
    }
    async fn replies(
        &self,
        _: &str,
        _: &str,
        _: u32,
        _: Option<&str>,
    ) -> slack_api::Result<HistoryPage> {
        Ok(no_history())
    }
    async fn user_info(&self, id: &str) -> slack_api::Result<User> {
        Ok(user(id, "Ann"))
    }
    async fn post_message(
        &self,
        _: &str,
        _: &str,
        _: Option<&str>,
        _: bool,
    ) -> slack_api::Result<Message> {
        Err(slack("unused"))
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
    /// Two pages of two messages.
    async fn search(&self, query: &str, page: u32) -> slack_api::Result<SearchPage> {
        self.0.call(format!("messages {query}|{page}")).await?;
        let matches = (0..2).map(|i| SearchMatch {
            ts: format!("{}.000100", 1_700_000_000 - page * 10 - i),
            channel_id: "C1".into(),
            channel_name: Some("general".into()),
            is_im: false,
            is_mpim: false,
            user: Some("U1".into()),
            username: None,
            text: query.into(),
            thread_ts: None,
        });
        Ok(SearchPage {
            total: 4,
            page,
            pages: 2,
            matches: matches.collect(),
        })
    }
    /// Three pages of one file, F1 to F3.
    async fn search_files(&self, query: &str, page: u32) -> slack_api::Result<FilePage> {
        self.0.call(format!("files {query}|{page}")).await?;
        Ok(FilePage {
            files: vec![FileEntry {
                file: File {
                    id: format!("F{page}"),
                    name: Some("plan.pdf".into()),
                    filetype: Some("pdf".into()),
                    url_private: Some(URL.into()),
                    ..File::default()
                },
                user: Some("U1".into()),
                created: Some(1_700_000_000),
                channels: vec![],
                groups: vec![],
                ims: vec![],
            }],
            total: Some(3),
            page,
            has_more: page < 3,
        })
    }
    async fn search_people(
        &self,
        _: &str,
        query: &str,
        page: u32,
    ) -> slack_api::Result<PeoplePage> {
        self.0.call(format!("people {query}|{page}")).await?;
        Ok(PeoplePage {
            people: vec![user("U5", "Plank")],
            total: None,
            page,
            has_more: false,
        })
    }
    async fn conversations_list(&self, _: Option<&str>, _: u32) -> slack_api::Result<ChannelsPage> {
        self.0.call("list".into()).await?;
        Ok(ChannelsPage {
            channels: vec![
                info("C1", "general"),
                info("C7", "planning"),
                info("C8", "old-plan"),
            ],
            next_cursor: None,
        })
    }
    async fn join(&self, channel: &str) -> slack_api::Result<ChannelInfo> {
        Ok(info(channel, "planning"))
    }
    async fn download_media(
        &self,
        url: &str,
        _: usize,
        _: bool,
        part: &std::path::Path,
    ) -> Result<Option<String>, MediaError> {
        self.0.downloads.lock().unwrap().push(url.into());
        std::fs::write(part, b"%PDF").unwrap();
        Ok(Some("application/pdf".into()))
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

    fn send(&self, query: &str, tab: SearchTab, page: u32) {
        self.core.send(Command::Search {
            query: query.into(),
            tab,
            page,
        });
    }

    /// Sends a search and waits until its tab no longer loads.
    async fn search(&self, query: &str, tab: SearchTab, page: u32) -> SearchView {
        self.send(query, tab, page);
        self.barrier().await;
        self.found(|s| s.query == query && s.state(tab).status != SearchStatus::Loading)
            .await
    }

    async fn found(&self, pred: impl Fn(&SearchView) -> bool) -> SearchView {
        let v = self.until(|v| v.search.as_ref().is_some_and(&pred)).await;
        v.search.clone().unwrap()
    }

    /// Every command sent and every answer released before this was handled.
    async fn barrier(&self) {
        static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let text = format!("barrier {n}");
        self.core.send(Command::ShowToast { text: text.clone() });
        self.until(|v| v.toast.as_ref().is_some_and(|t| t.text == text))
            .await;
    }
}

async fn start() -> Run {
    start_with(MediaOptions::default()).await
}

async fn start_with(media: MediaOptions) -> Run {
    start_shared(media, Shared::default()).await
}

async fn start_shared(media: MediaOptions, s: Shared) -> Run {
    let s = Arc::new(s);
    let n = Arc::new(Notify::new());
    let notify = n.clone();
    let core = Core::start_in_runtime(
        Store::open_in_memory().unwrap(),
        Fake(s.clone()),
        chrono_tz::UTC,
        media,
        move || notify.notify_one(),
    );
    let run = Run { core, n, s };
    run.until(|v| v.status == Status::Ready).await;
    run.s.take();
    run
}

fn channel_rows(s: &SearchView) -> Vec<(&str, bool)> {
    let rows = s.tabs.channels.rows.iter();
    rows.map(|r| (r.name.as_str(), r.joined)).collect()
}

fn file_ids(s: &SearchView) -> Vec<&str> {
    s.tabs.files.rows.iter().map(|f| f.id.as_str()).collect()
}

#[tokio::test(start_paused = true)]
async fn each_tab_keeps_its_own_page_and_error() {
    let r = start().await;
    r.s.fail("people plan|1");
    r.search("plan", SearchTab::Messages, 1).await;
    r.search("plan", SearchTab::Messages, 2).await;
    let s = r.search("plan", SearchTab::Files, 1).await;
    assert_eq!(s.tab, SearchTab::Files);
    let s2 = r.search("plan", SearchTab::People, 1).await;
    assert_eq!(s2.tab, SearchTab::People);

    let m = &s2.tabs.messages;
    assert_eq!((m.rows.len(), m.state.page), (4, 2));
    assert_eq!((m.state.total, m.state.has_more), (Some(4), false));
    let f = &s2.tabs.files;
    assert_eq!((f.rows.len(), f.state.page), (1, 1));
    assert_eq!((f.state.total, f.state.has_more), (Some(3), true));
    let people = &s2.tabs.people;
    assert_eq!(
        people.state.status,
        SearchStatus::Error("Couldn't search. Try again.".into())
    );
    assert_eq!(people.state.total, None);
    // Channels never opened.
    assert_eq!(s2.tabs.channels.state, TabState::default());

    // The retry loads that tab only.
    r.s.take();
    let s = r.search("plan", SearchTab::People, 1).await;
    assert_eq!(r.s.take(), ["people plan|1"]);
    let p = &s.tabs.people.rows[0];
    assert_eq!((p.id.as_str(), p.name.as_str()), ("U5", "Plank"));
    assert_eq!(p.title, "Engineer");
    assert_eq!(s.tabs.people.state.total, None, "a full page: unknown");
    assert_eq!(s.tabs.messages.rows.len(), 4);
}

#[tokio::test(start_paused = true)]
async fn a_late_answer_for_an_old_query_is_dropped_on_every_tab() {
    let r = start().await;
    let gates = ["messages plan|1", "files plan|1", "people plan|1", "list"].map(|c| r.s.gate(c));
    for tab in SearchTab::ALL {
        r.send("plan", tab, 1);
    }
    // The new query keeps the tab it is sent with and loads that one only.
    let s = r.search("general", SearchTab::Files, 1).await;
    assert_eq!((s.tab, file_ids(&s)), (SearchTab::Files, vec!["F1"]));
    for g in gates {
        g.add_permits(1);
    }
    r.barrier().await;
    let s = r.found(|_| true).await;
    assert_eq!(s.query, "general");
    for tab in [SearchTab::Messages, SearchTab::Channels, SearchTab::People] {
        assert_eq!(*s.state(tab), TabState::default(), "{tab:?}");
    }
    assert!(s.tabs.messages.rows.is_empty() && s.tabs.people.rows.is_empty());
    // The channel list itself is kept, and filtered for the new query.
    r.s.take();
    let s = r.search("general", SearchTab::Channels, 1).await;
    assert_eq!(channel_rows(&s), [("general", true)]);
    assert!(r.s.take().is_empty());
}

#[tokio::test(start_paused = true)]
async fn switching_tab_loads_once() {
    let r = start().await;
    for tab in SearchTab::ALL {
        r.search("plan", tab, 1).await;
    }
    let first = ["messages plan|1", "files plan|1", "list", "people plan|1"];
    assert_eq!(r.s.take(), first);
    for tab in SearchTab::ALL {
        let s = r.search("plan", tab, 1).await;
        assert_eq!(s.tab, tab);
        assert_eq!(s.current().status, SearchStatus::Done);
    }
    assert!(r.s.take().is_empty());
    // The same tab again is a new search: every tab starts over.
    r.search("plan", SearchTab::People, 1).await;
    let s = r.search("plan", SearchTab::People, 1).await;
    assert_eq!(s.tabs.files.state, TabState::default());
    assert_eq!(r.s.take(), ["people plan|1", "people plan|1"]);
}

#[tokio::test(start_paused = true)]
async fn modifiers_are_stripped_for_channels_and_people() {
    let r = start().await;
    let q = "plan from:@me in:#general after:2024-01-01 -draft";
    for tab in SearchTab::ALL {
        r.search(q, tab, 1).await;
    }
    let full = "from:@me in:#general after:2024-01-01 plan -draft|1";
    assert_eq!(
        r.s.take(),
        [
            format!("messages {full}"),
            format!("files {full}"),
            "list".into(),
            "people plan|1".into()
        ]
    );
    let s = r.found(|_| true).await;
    assert_eq!(
        channel_rows(&s),
        [
            ("old-plan", false),
            ("plan-secret", true),
            ("planning", false)
        ]
    );

    // Only modifiers: nothing to look for, no call, no error.
    for tab in [SearchTab::Channels, SearchTab::People] {
        let s = r.search("from:@me", tab, 1).await;
        let st = s.current();
        assert_eq!((&st.status, st.total), (&SearchStatus::Done, Some(0)));
    }
    let s = r.found(|_| true).await;
    assert!(s.tabs.channels.rows.is_empty() && s.tabs.people.rows.is_empty());
    assert!(r.s.take().is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_failed_page_keeps_loaded_rows() {
    let r = start().await;
    r.search("plan", SearchTab::Files, 1).await;
    r.s.fail("files plan|2");
    let s = r.search("plan", SearchTab::Files, 2).await;
    let st = s.current();
    assert!(matches!(st.status, SearchStatus::Error(_)));
    assert_eq!((st.page, st.has_more), (1, true));
    assert_eq!(file_ids(&s), ["F1"]);
    // The retry asks for the page after the last loaded one.
    let s = r.search("plan", SearchTab::Files, st.page + 1).await;
    assert_eq!(s.current().status, SearchStatus::Done);
    assert_eq!(file_ids(&s), ["F1", "F2"]);

    // A failed channel list keeps the cached channels, and its retry loads it.
    r.s.fail("list");
    let s = r.search("plan", SearchTab::Channels, 1).await;
    assert!(matches!(s.current().status, SearchStatus::Error(_)));
    assert_eq!(channel_rows(&s), [("plan-secret", true)]);
    let s = r
        .search("plan", SearchTab::Channels, s.current().page + 1)
        .await;
    assert_eq!(s.current().total, Some(3));
    assert_eq!(file_ids(&s), ["F1", "F2"], "other tabs untouched");
}

#[tokio::test(start_paused = true)]
async fn a_search_result_file_downloads() {
    let dir = std::env::temp_dir().join(format!("slack-core-search-tabs-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let r = start_with(MediaOptions {
        downloads_dir: Some(dir.clone()),
        ..MediaOptions::default()
    })
    .await;
    let s = r.search("plan", SearchTab::Files, 1).await;
    assert_eq!(s.tabs.files.rows[0].name, "plan.pdf");
    r.core.send(Command::DownloadViewFile { id: "F1".into() });
    let v = r
        .until(|v| v.downloads.get("F1") == Some(&DownloadState::Done))
        .await;
    assert_eq!(file_ids(v.search.as_ref().unwrap()), ["F1"]);
    assert_eq!(*r.s.downloads.lock().unwrap(), [URL]);
    assert_eq!(std::fs::read(dir.join("plan.pdf")).unwrap(), b"%PDF");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[tokio::test(start_paused = true)]
async fn joining_from_the_results_marks_the_row_joined() {
    let r = start().await;
    let before = r.search("plan", SearchTab::Channels, 1).await;
    assert!(channel_rows(&before).contains(&("planning", false)));
    r.core.send(Command::Join {
        channel: "C7".into(),
    });
    let s = r
        .found(|s| channel_rows(s).contains(&("planning", true)))
        .await;
    assert_eq!(s.tab, SearchTab::Channels, "the results stay open");
    let order = |s: &SearchView| -> Vec<String> {
        let rows = s.tabs.channels.rows.iter();
        rows.map(|r| r.id.clone()).collect()
    };
    assert_eq!(order(&s), order(&before));
}

#[tokio::test(start_paused = true)]
async fn reopening_returns_to_the_same_tab_and_rows() {
    let r = start().await;
    r.search("plan", SearchTab::Messages, 1).await;
    let gate = r.s.gate("people plan|1");
    r.send("plan", SearchTab::People, 1);
    let before = r.search("plan", SearchTab::Files, 1).await;
    // Opening a result closes the results; the answer still on its way is dropped.
    r.core.send(Command::OpenChannel("C1".into()));
    r.until(|v| v.search.is_none()).await;
    gate.add_permits(1);
    r.barrier().await;
    r.s.take();

    r.core.send(Command::Back);
    let s = r.found(|_| true).await;
    assert_eq!(s.tab, SearchTab::Files);
    assert_eq!(s.tabs.files, before.tabs.files);
    assert_eq!(s.tabs.messages, before.tabs.messages);
    assert_eq!(s.tabs.people.state, TabState::default());
    assert!(r.s.take().is_empty(), "nothing loads again");
    // The tab whose answer was dropped loads when opened.
    gate.add_permits(1);
    let s = r.search("plan", SearchTab::People, 1).await;
    assert_eq!(s.tabs.people.rows.len(), 1);
}

/// Back after a result opened from the search returns to the search on its tab; Forward goes
/// on to the result. A result opened with no search open leaves Back as it was.
#[tokio::test(start_paused = true)]
async fn back_from_a_search_result_reopens_the_search_on_its_tab() {
    let r = start().await;
    r.core.send(Command::OpenChannel("C2".into()));
    r.until(|v| v.selected.as_deref() == Some("C2")).await;
    r.search("plan", SearchTab::Messages, 1).await;
    let before = r.search("plan", SearchTab::Files, 1).await;
    r.core.send(Command::OpenChannel("C1".into()));
    r.until(|v| v.search.is_none() && v.selected.as_deref() == Some("C1"))
        .await;
    r.s.take();

    r.core.send(Command::Back);
    let s = r.found(|_| true).await;
    assert_eq!(s.tab, SearchTab::Files);
    assert_eq!(s.tabs.files, before.tabs.files);
    assert!(r.s.take().is_empty(), "nothing loads again");

    r.core.send(Command::Forward);
    r.until(|v| v.search.is_none() && v.selected.as_deref() == Some("C1"))
        .await;
    // Back twice: the search, then the channel before it.
    r.core.send(Command::Back);
    r.found(|s| s.tab == SearchTab::Files).await;
    r.core.send(Command::Back);
    r.until(|v| v.search.is_none() && v.selected.as_deref() == Some("C2"))
        .await;
    assert!(r.s.take().is_empty());
}

/// A new search while another was left behind drops the old entry: Back from the open search
/// goes to the place before it, Forward reopens it.
#[tokio::test(start_paused = true)]
async fn back_from_a_second_search_goes_to_the_place_before_it() {
    let r = start().await;
    r.core.send(Command::OpenChannel("C2".into()));
    r.until(|v| v.selected.as_deref() == Some("C2")).await;
    r.search("plan", SearchTab::Messages, 1).await;
    r.core.send(Command::OpenChannel("C1".into()));
    r.until(|v| v.search.is_none() && v.selected.as_deref() == Some("C1"))
        .await;
    r.search("other", SearchTab::Messages, 1).await;
    // Typing another query in the open search adds nothing.
    r.search("another", SearchTab::Messages, 1).await;
    let v = r.core.view();
    assert!(v.can_back && !v.can_forward);

    r.core.send(Command::Back);
    let v = r
        .until(|v| v.search.is_none() && v.selected.as_deref() == Some("C1"))
        .await;
    assert!(v.can_back && v.can_forward);
    r.core.send(Command::Forward);
    let s = r.found(|s| s.query == "another").await;
    assert_eq!(s.tab, SearchTab::Messages);
    r.core.send(Command::Back);
    r.until(|v| v.search.is_none() && v.selected.as_deref() == Some("C1"))
        .await;
    // The old search is gone: Back goes on to C2, never to "plan".
    r.core.send(Command::Back);
    let v = r
        .until(|v| v.search.is_none() && v.selected.as_deref() == Some("C2"))
        .await;
    assert!(!v.can_back);
}

/// A search reopened by Back and closed by hand leaves history at the channel then shown.
#[tokio::test(start_paused = true)]
async fn closing_a_reopened_search_keeps_its_channel_reachable() {
    let r = start().await;
    r.core.send(Command::OpenChannel("C2".into()));
    r.until(|v| v.selected.as_deref() == Some("C2")).await;
    r.search("plan", SearchTab::Messages, 1).await;
    r.core.send(Command::OpenChannel("C1".into()));
    r.until(|v| v.search.is_none() && v.selected.as_deref() == Some("C1"))
        .await;
    r.core.send(Command::Back);
    r.found(|_| true).await;
    r.core.send(Command::CloseSearch);
    r.until(|v| v.search.is_none() && v.selected.as_deref() == Some("C1"))
        .await;
    r.core.send(Command::OpenChannel("C2".into()));
    r.until(|v| v.selected.as_deref() == Some("C2")).await;
    r.core.send(Command::Back);
    let v = r
        .until(|v| v.search.is_none() && v.selected.as_deref() == Some("C1"))
        .await;
    assert!(v.can_forward);
    r.core.send(Command::Back);
    let v = r.until(|v| v.selected.as_deref() == Some("C2")).await;
    assert!(v.search.is_none() && !v.can_back);
}

/// A view opened in the open search is recorded after it: Back reopens the search (thread
/// pane closed), Forward shows the view.
#[tokio::test(start_paused = true)]
async fn back_from_a_view_opened_in_search_reopens_the_search() {
    let r = start().await;
    r.core.send(Command::OpenChannel("C2".into()));
    r.until(|v| v.selected.as_deref() == Some("C2")).await;
    r.search("plan", SearchTab::Messages, 1).await;
    r.core.send(Command::OpenView(ViewKind::Files));
    r.until(|v| v.search.is_none() && v.view.is_some()).await;
    r.core.send(Command::Back);
    let v = r
        .until(|v| v.search.as_ref().is_some_and(|s| s.query == "plan"))
        .await;
    assert!(v.view.is_none() && v.can_back && v.can_forward);
    r.core.send(Command::Forward);
    let v = r.until(|v| v.search.is_none() && v.view.is_some()).await;
    assert!(v.can_back && !v.can_forward);
}

#[tokio::test(start_paused = true)]
async fn back_without_a_search_goes_to_the_previous_conversation() {
    let r = start().await;
    r.core.send(Command::OpenChannel("C2".into()));
    r.until(|v| v.selected.as_deref() == Some("C2")).await;
    r.core.send(Command::OpenChannel("C1".into()));
    r.until(|v| v.selected.as_deref() == Some("C1")).await;
    r.core.send(Command::Back);
    let v = r.until(|v| v.selected.as_deref() == Some("C2")).await;
    assert!(v.search.is_none());
}

/// The names the channel browser lists for `query`, once its list is loaded.
async fn browse(r: &Run, query: &str) -> Vec<String> {
    r.core.send(Command::BrowseChannels {
        query: query.into(),
    });
    let done = |b: &Browser| b.query == query && !b.loading;
    let v = r
        .until(|v| v.browser.as_ref().is_some_and(|b| done(b)))
        .await;
    let rows = &v.browser.as_ref().unwrap().rows;
    rows.iter().map(|c| c.name.clone()).collect()
}

/// The list answers with the name from before a rename that the sidebar already has.
#[tokio::test(start_paused = true)]
async fn a_joined_channel_goes_by_its_sidebar_name_over_the_lists() {
    let s = Shared::default();
    *s.c1_name.lock().unwrap() = Some("lobby".into());
    let r = start_shared(MediaOptions::default(), s).await;
    let s = r.search("lobby", SearchTab::Channels, 1).await;
    assert_eq!(channel_rows(&s), [("lobby", true)]);
    assert_eq!(s.tabs.channels.rows[0].members, "3 members", "of the list");
    let s = r.search("general", SearchTab::Channels, 1).await;
    assert!(channel_rows(&s).is_empty());

    assert_eq!(browse(&r, "lobby").await, ["lobby"]);
    assert!(browse(&r, "general").await.is_empty());
}

/// A rename missed while offline: only the next full sync brings it.
#[tokio::test(start_paused = true)]
async fn a_full_sync_with_a_new_name_rebuilds_the_open_rows() {
    let r = start().await;
    let s = r.search("l", SearchTab::Channels, 1).await;
    assert!(channel_rows(&s).contains(&("general", true)));
    assert!(browse(&r, "l").await.contains(&"general".to_string()));

    *r.s.c1_name.lock().unwrap() = Some("lobby".into());
    r.core.send(Command::Refresh);
    let s = r
        .found(|s| channel_rows(s).contains(&("lobby", true)))
        .await;
    assert!(!channel_rows(&s).contains(&("general", true)));
    let v = r.core.view();
    let rows = &v.browser.as_ref().unwrap().rows;
    let c1 = rows.iter().find(|c| c.id == "C1").unwrap();
    assert_eq!(c1.name, "lobby");
}
