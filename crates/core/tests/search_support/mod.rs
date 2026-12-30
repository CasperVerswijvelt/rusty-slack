//! A fake source and the running core for the search tests.
#![allow(dead_code)]

use slack_api::{
    AuthTest, ChannelInfo, ChannelsPage, Conversation, ConversationKind as ConvKind, Counts, File,
    FileEntry, FilePage, HistoryPage, MediaError, Message, PeoplePage, SearchMatch, SearchPage,
    SearchSort, Team, User, UserBoot,
};
use slack_core::*;
use slack_store::Store;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::{Notify, Semaphore};

pub(crate) const URL: &str = "https://files.slack.com/files-pri/T1-F1/plan.pdf";

#[derive(Default)]
pub(crate) struct Shared {
    /// Every search and channel list call, as "tab query|page" or "list".
    pub(crate) calls: Mutex<Vec<String>>,
    /// Calls that fail once.
    pub(crate) fail_once: Mutex<HashSet<String>>,
    /// Calls that wait for a permit.
    pub(crate) gates: Mutex<HashMap<String, Arc<Semaphore>>>,
    pub(crate) downloads: Mutex<Vec<String>>,
    /// What the boot calls C1; "general" when unset, as the channel list always does.
    pub(crate) c1_name: Mutex<Option<String>>,
    /// When set, the people U1 and U5 have a palm tree status ending then (0: never).
    pub(crate) status_end: Mutex<Option<i64>>,
    /// When set, the files `search.files` pages over, 20 a page, newest first.
    pub(crate) files: Mutex<Option<Vec<String>>>,
    /// The gateway, when a test sends events.
    pub(crate) gateway: Mutex<Option<Realtime>>,
}

impl Shared {
    fn with_status(&self, mut u: User) -> User {
        if let Some(end) = *self.status_end.lock().unwrap() {
            u.status_emoji = Some(":palm_tree:".into());
            u.status_expiration = Some(end);
        }
        u
    }

    pub(crate) async fn call(&self, call: String) -> slack_api::Result<()> {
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
    pub(crate) fn take(&self) -> Vec<String> {
        std::mem::take(&mut self.calls.lock().unwrap())
    }

    pub(crate) fn fail(&self, call: &str) {
        self.fail_once.lock().unwrap().insert(call.into());
    }

    pub(crate) fn gate(&self, call: &str) -> Arc<Semaphore> {
        let g = Arc::new(Semaphore::new(0));
        self.gates.lock().unwrap().insert(call.into(), g.clone());
        g
    }
}

pub(crate) fn slack(code: &str) -> slack_api::Error {
    slack_api::Error::Slack { code: code.into() }
}

pub(crate) fn user(id: &str, name: &str) -> User {
    User {
        id: id.into(),
        name: name.to_lowercase(),
        real_name: Some(format!("{name} Real")),
        display_name: Some(name.into()),
        title: Some("Engineer".into()),
        ..Default::default()
    }
}

pub(crate) fn info(id: &str, name: &str) -> ChannelInfo {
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

pub(crate) fn conv(id: &str, name: &str, is_private: bool) -> Conversation {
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

pub(crate) fn no_history() -> HistoryPage {
    HistoryPage {
        messages: vec![],
        has_more: false,
        next_cursor: None,
    }
}

pub(crate) struct Fake(pub(crate) Arc<Shared>);

impl AppSource for Fake {}
impl slack_core::ChannelAdminSource for Fake {}
impl PeopleSource for Fake {}

impl SlackSource for Fake {
    fn realtime(&self, _: &str) -> Option<Realtime> {
        self.0.gateway.lock().unwrap().take()
    }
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
        Ok(self.0.with_status(user(id, "Ann")))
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
            files: Vec::new(),
            ts: format!("{}.000100", 1_700_000_000 - page * 10 - i),
            channel_id: "C1".into(),
            channel_name: Some("general".into()),
            is_im: false,
            is_mpim: false,
            user: Some("U1".into()),
            username: None,
            text: query.into(),
            thread_ts: None,
            me: false,
        });
        Ok(SearchPage {
            total: 4,
            page,
            pages: 2,
            matches: matches.collect(),
        })
    }
    /// Another order: the same two pages, the order in each text.
    async fn search_sorted(
        &self,
        query: &str,
        page: u32,
        sort: SearchSort,
    ) -> slack_api::Result<SearchPage> {
        if sort == SearchSort::Relevant {
            return self.search(query, page).await;
        }
        let order = format!("{sort:?}").to_lowercase();
        self.0
            .call(format!("messages {query}|{page} {order}"))
            .await?;
        let matches = (0..2).map(|i| SearchMatch {
            files: Vec::new(),
            ts: format!("{}.000100", 1_600_000_000 - page * 10 - i),
            channel_id: "C1".into(),
            channel_name: Some("general".into()),
            is_im: false,
            is_mpim: false,
            user: Some("U1".into()),
            username: None,
            text: order.clone(),
            thread_ts: None,
            me: false,
        });
        Ok(SearchPage {
            total: 4,
            page,
            pages: 2,
            matches: matches.collect(),
        })
    }
    /// `search.files`: two pages of one file.
    async fn search_files_sorted(
        &self,
        query: &str,
        page: u32,
        sort: SearchSort,
    ) -> slack_api::Result<FilePage> {
        let order = format!("{sort:?}").to_lowercase();
        self.0
            .call(format!("search.files {query}|{page} {order}"))
            .await?;
        Ok(FilePage {
            files: vec![FileEntry {
                shares: vec![],
                file: File {
                    id: format!("S{page}"),
                    name: Some("plan.pdf".into()),
                    ..File::default()
                },
                user: Some("U1".into()),
                created: Some(1_600_000_000),
                channels: vec!["C1".into()],
                groups: vec![],
                ims: vec![],
            }],
            total: Some(2),
            page,
            has_more: page < 2,
        })
    }
    /// `search.modules`, which names no channel. Three pages of one file, F1 to F3.
    async fn search_files(&self, query: &str, page: u32) -> slack_api::Result<FilePage> {
        self.0.call(format!("files {query}|{page}")).await?;
        if let Some(all) = self.0.files.lock().unwrap().as_ref() {
            let skip = (page as usize - 1) * 20;
            let ids = all.iter().skip(skip).take(20);
            return Ok(FilePage {
                files: ids.map(|id| found_file(id)).collect(),
                total: Some(all.len() as u32),
                page,
                has_more: skip + 20 < all.len(),
            });
        }
        Ok(FilePage {
            files: vec![FileEntry {
                shares: vec![],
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
            people: vec![self.0.with_status(user("U5", "Plank"))],
            total: None,
            page,
            has_more: false,
        })
    }
    async fn conversations_list(
        &self,
        _: Option<&str>,
        _: u32,
        _: slack_api::ChannelListing,
    ) -> slack_api::Result<ChannelsPage> {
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

pub(crate) struct Run {
    pub(crate) core: Core,
    pub(crate) n: Arc<Notify>,
    pub(crate) s: Arc<Shared>,
}

impl Run {
    pub(crate) async fn until(&self, pred: impl Fn(&ViewState) -> bool) -> Arc<ViewState> {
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

    pub(crate) fn send(&self, query: &str, tab: SearchTab, page: u32) {
        self.core.send(Command::Search {
            query: query.into(),
            tab,
            page,
        });
    }

    /// Sends a search and waits until its tab no longer loads.
    pub(crate) async fn search(&self, query: &str, tab: SearchTab, page: u32) -> SearchView {
        self.send(query, tab, page);
        self.barrier().await;
        self.found(|s| s.query == query && s.state(tab).status != SearchStatus::Loading)
            .await
    }

    pub(crate) async fn found(&self, pred: impl Fn(&SearchView) -> bool) -> SearchView {
        let v = self.until(|v| v.search.as_ref().is_some_and(&pred)).await;
        v.search.clone().unwrap()
    }

    /// Every command sent and every answer released before this was handled.
    pub(crate) async fn barrier(&self) {
        static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let text = format!("barrier {n}");
        self.core.send(Command::ShowToast { text: text.clone() });
        self.until(|v| v.toast.as_ref().is_some_and(|t| t.text == text))
            .await;
    }
}

pub(crate) async fn start() -> Run {
    start_with(MediaOptions::default()).await
}

pub(crate) async fn start_with(media: MediaOptions) -> Run {
    start_shared(media, Shared::default()).await
}

pub(crate) async fn start_shared(media: MediaOptions, s: Shared) -> Run {
    start_on(Store::open_in_memory().unwrap(), media, s).await
}

pub(crate) async fn start_on(store: Store, media: MediaOptions, s: Shared) -> Run {
    let s = Arc::new(s);
    let n = Arc::new(Notify::new());
    let notify = n.clone();
    let core = Core::start_in_runtime(store, Fake(s.clone()), chrono_tz::UTC, media, move || {
        notify.notify_one()
    });
    let run = Run { core, n, s };
    run.until(|v| v.status == Status::Ready).await;
    run.s.take();
    run
}

pub(crate) fn channel_rows(s: &SearchView) -> Vec<(&str, bool)> {
    let rows = s.tabs.channels.rows.iter();
    rows.map(|r| (r.name.as_str(), r.joined)).collect()
}

pub(crate) fn file_ids(s: &SearchView) -> Vec<&str> {
    s.tabs.files.rows.iter().map(|f| f.id.as_str()).collect()
}

fn found_file(id: &str) -> FileEntry {
    FileEntry {
        shares: vec![],
        file: File {
            id: id.into(),
            name: Some("plan.pdf".into()),
            ..File::default()
        },
        user: Some("U1".into()),
        created: Some(1_700_000_000),
        channels: vec![],
        groups: vec![],
        ims: vec![],
    }
}
