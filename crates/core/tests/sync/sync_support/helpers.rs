//! Smaller helpers shared by several sync test files.

use super::*;

pub fn demo_core(workspace: DemoWorkspace) -> (Core, Receiver<()>) {
    let (tx, rx) = channel();
    let tx = Mutex::new(tx);
    let source = Source::Demo {
        live: false,
        workspace,
    };
    let core = Core::start(
        std::path::PathBuf::new(),
        source,
        chrono_tz::UTC,
        None,
        Default::default(),
        move || {
            let _ = tx.lock().unwrap().send(());
        },
    );
    (core, rx)
}

pub fn row_ids(v: &ViewState) -> HashSet<String> {
    v.sections
        .iter()
        .flat_map(|s| &s.rows)
        .map(|r| r.id.clone())
        .collect()
}

pub fn start_demo() -> (Core, Receiver<()>) {
    let (tx, rx) = channel();
    let tx = Mutex::new(tx);
    let core = Core::start(
        std::path::PathBuf::new(),
        Source::Demo {
            live: false,
            workspace: DemoWorkspace::Main,
        },
        chrono_tz::Europe::Brussels,
        None,
        Default::default(),
        move || {
            let _ = tx.lock().unwrap().send(());
        },
    );
    (core, rx)
}

pub fn demo_id(v: &ViewState, name: &str) -> String {
    v.sections
        .iter()
        .flat_map(|s| &s.rows)
        .find(|r| r.name == name)
        .unwrap()
        .id
        .clone()
}

pub fn page(msgs: &[(&str, &str, &str)], has_more: bool) -> HistoryPage {
    // Newest first, as Slack returns them.
    HistoryPage {
        messages: msgs
            .iter()
            .rev()
            .map(|(ts, u, text)| api_msg(ts, u, text))
            .collect(),
        has_more,
        next_cursor: has_more.then(|| "next".into()),
    }
}

pub fn open(core: &Core, rx: &Receiver<()>, id: &str, n: usize) -> Arc<ViewState> {
    core.send(Command::OpenChannel(id.into()));
    wait_for(core, rx, |v| {
        v.selected.as_deref() == Some(id) && v.messages.len() == n
    })
}

pub fn counts_for(id: &str, last_read: Option<&str>) -> Counts {
    Counts {
        channels: vec![ConversationCounts {
            id: id.into(),
            has_unreads: last_read != Some("1700000300.000100"),
            mention_count: 0,
            latest: Some("1700000300.000100".into()),
            last_read: last_read.map(Into::into),
        }],
        mpims: vec![],
        ims: vec![],
        threads: Default::default(),
    }
}

pub fn unread_fake(last_read: &str) -> Fake {
    let mut f = fake(AuthResult::Ok);
    f.counts = counts_for("C1", Some(last_read));
    f.history.insert(
        "C1".into(),
        page(
            &[
                ("1700000100.000100", "U1", "read"),
                ("1700000200.000100", "U2", "new"),
                ("1700000300.000100", "U1", "newer"),
            ],
            false,
        ),
    );
    f
}

/// A thread page: parent first, then replies oldest first, as Slack returns them.
pub fn thread_page(
    parent: &str,
    replies: &[(&str, &str, &str)],
    more: Option<&str>,
) -> HistoryPage {
    let parent = Message {
        thread_ts: Some(parent.into()),
        reply_count: replies.len() as u32,
        ..api_msg(parent, "U1", "parent")
    };
    let replies = replies.iter().map(|(ts, u, text)| Message {
        thread_ts: Some(parent.ts.clone()),
        ..api_msg(ts, u, text)
    });
    HistoryPage {
        messages: std::iter::once(parent.clone()).chain(replies).collect(),
        has_more: more.is_some(),
        next_cursor: more.map(Into::into),
    }
}

/// A session store whose Keychain read waits until the test lets it go.
pub struct SlowSessions {
    pub teams: Vec<String>,
    pub release: Mutex<Receiver<()>>,
}

impl slack_auth::SessionStore for SlowSessions {
    fn save(&self, _: &slack_auth::StoredSession) -> slack_auth::Result<()> {
        Ok(())
    }
    fn load_all(&self) -> slack_auth::Result<Vec<slack_auth::StoredSession>> {
        let _ = self.release.lock().unwrap().recv();
        Ok(Vec::new())
    }
    fn delete(&self, _: &str) -> slack_auth::Result<()> {
        Ok(())
    }
    fn team_ids(&self) -> slack_auth::Result<Vec<String>> {
        Ok(self.teams.clone())
    }
}

/// A session store that lists `teams` and answers each `load_all` with the next of `loads`
/// (the last repeats), after `gate` lets it go when set.
pub struct ScriptedSessions {
    pub teams: Vec<String>,
    pub loads: Mutex<Vec<slack_auth::Result<Vec<slack_auth::StoredSession>>>>,
    pub gate: Option<Mutex<Receiver<()>>>,
    pub calls: Arc<AtomicUsize>,
    pub deleted: Arc<Mutex<Vec<String>>>,
}

impl slack_auth::SessionStore for ScriptedSessions {
    fn save(&self, _: &slack_auth::StoredSession) -> slack_auth::Result<()> {
        Ok(())
    }
    fn load_all(&self) -> slack_auth::Result<Vec<slack_auth::StoredSession>> {
        if let Some(g) = &self.gate {
            let _ = g.lock().unwrap().recv_timeout(Duration::from_secs(10));
        }
        self.calls.fetch_add(1, Ordering::SeqCst);
        let mut loads = self.loads.lock().unwrap();
        if loads.len() > 1 {
            return loads.remove(0);
        }
        match &loads[0] {
            Ok(s) => Ok(s.clone()),
            Err(_) => Err(slack_auth::Error::Keychain("denied".into())),
        }
    }
    fn delete(&self, team_id: &str) -> slack_auth::Result<()> {
        self.deleted.lock().unwrap().push(team_id.into());
        Ok(())
    }
    fn team_ids(&self) -> slack_auth::Result<Vec<String>> {
        Ok(self.teams.clone())
    }
}

/// A temp folder of this test's own, removed when the guard drops: keep it bound.
pub fn scratch() -> (CoreDir, std::path::PathBuf) {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().to_path_buf();
    (CoreDir(tmp), dir)
}

/// A temp dir for a core with threads of its own: one still writing its cache as the test ends
/// makes a single removal fail, so this removes until the folder is gone.
pub struct CoreDir(tempfile::TempDir);

impl Drop for CoreDir {
    fn drop(&mut self) {
        let path = self.0.path();
        let deadline = Instant::now() + Duration::from_secs(10);
        while std::fs::remove_dir_all(path).is_err() && path.exists() && Instant::now() < deadline {
            std::thread::yield_now();
        }
    }
}

/// A file cache in its own temp dir, so a test can read it back over a second connection.
pub fn file_store() -> (CoreDir, Store, std::path::PathBuf) {
    let (tmp, dir) = scratch();
    let path = dir.join("cache.sqlite");
    let store = Store::open(&path).unwrap();
    (tmp, store, path)
}

/// One highlight range.
pub fn one(start: usize, end: usize) -> Vec<std::ops::Range<usize>> {
    std::iter::once(start..end).collect()
}

pub fn search_match(channel: &str, ts: &str, user: &str, text: &str) -> slack_api::SearchMatch {
    slack_api::SearchMatch {
        files: Vec::new(),
        ts: ts.into(),
        channel_id: channel.into(),
        channel_name: Some("general".into()),
        is_im: false,
        is_mpim: false,
        user: Some(user.into()),
        username: None,
        text: text.into(),
        thread_ts: None,
    }
}

pub fn search_page(
    matches: Vec<slack_api::SearchMatch>,
    total: u32,
    page: u32,
) -> slack_api::SearchPage {
    slack_api::SearchPage {
        total,
        page,
        pages: total.div_ceil(20),
        matches,
    }
}

pub fn search(core: &Core, query: &str, page: u32) {
    core.send(Command::Search {
        query: query.into(),
        tab: SearchTab::Messages,
        page,
    });
}

pub fn search_done(v: &ViewState, query: &str) -> bool {
    v.search
        .as_ref()
        .is_some_and(|s| s.query == query && s.current().status != SearchStatus::Loading)
}

pub fn ready(f: Fake) -> (Core, Receiver<()>) {
    let (core, rx) = start(cached_store(), f);
    wait_for(&core, &rx, |v| v.status == Status::Ready);
    (core, rx)
}

/// The names in the sidebar came: they are not waited for by [`Status::Ready`].
pub fn named(v: &ViewState) -> bool {
    let mut rows = v.sections.iter().flat_map(|s| &s.rows);
    rows.all(|r| !r.name.contains("Unknown user"))
}

pub fn cached_msg(channel: &str, ts: &str, text: &str) -> MessageRecord {
    MessageRecord {
        root: None,
        channel: channel.into(),
        ts: ts.into(),
        user: Some("U1".into()),
        text: text.into(),
        edited: false,
        reply_count: 0,
        subtype: None,
        author_name: None,
        bot_id: None,
        app_id: None,
        bot: None,
        thread_ts: None,
        latest_reply: None,
        reply_users: Vec::new(),
        reactions: vec![],
        files: vec![],
        files_deleted: false,
        attachments: Vec::new(),
        blocks: Vec::new(),
        pinned_to: Vec::new(),
        rich_text: Vec::new(),
    }
}

pub fn texts(v: &ViewState) -> Vec<String> {
    v.messages
        .iter()
        .flat_map(|r| &r.spans)
        .map(|s| match s {
            Span::Text { text, .. } => text.clone(),
            other => format!("{other:?}"),
        })
        .collect()
}

pub const HELLO: &str = "1700000100.000100";

pub const MINE: &str = "1700000200.000100";

/// C1 with someone's "hello" and your own "mine" (with a 👍 from U1), both read.
pub fn writes_fake() -> Fake {
    let mut f = fake(AuthResult::Ok);
    let mut p = page(&[(HELLO, "U1", "hello"), (MINE, "U0", "mine")], false);
    // Newest first: `messages[1]` is "hello".
    p.messages[1].reactions = vec![slack_api::Reaction {
        name: "+1".into(),
        count: 1,
        users: vec!["U1".into()],
    }];
    f.history.insert("C1".into(), p);
    f
}

pub fn ready_on(store: Store, f: Fake, id: &str, n: usize) -> (Core, Receiver<()>) {
    let (core, rx) = start(store, f);
    wait_for(&core, &rx, |v| v.status == Status::Ready);
    open(&core, &rx, id, n);
    (core, rx)
}

pub fn send(channel: &str, text: &str) -> Command {
    Command::Send {
        channel: channel.into(),
        thread_ts: None,
        text: text.into(),
        broadcast: false,
    }
}

pub fn last_row(v: &ViewState) -> &MessageRow {
    v.messages.last().unwrap()
}

pub fn writes_of(f: &Fake) -> Arc<Mutex<Vec<String>>> {
    f.writes.clone()
}

/// Like [`settle`] without opening a channel, which would close a search: waits until the core
/// has been quiet for a moment.
pub fn settle_quiet(core: &Core, rx: &Receiver<()>) {
    core.send(Command::CloseThread);
    while rx.recv_timeout(Duration::from_millis(100)).is_ok() {}
}

/// Waits until every queued command ran: commands run in order, so once C2 shows the ones
/// before it were handled (their spawned work may still run).
pub fn settle(core: &Core, rx: &Receiver<()>) {
    core.send(Command::OpenChannel("C2".into()));
    wait_for(core, rx, |v| v.selected.as_deref() == Some("C2"));
}

pub fn blank_info() -> slack_api::ConversationInfo {
    let note = || slack_api::ConversationNote {
        value: String::new(),
        creator: None,
        last_set: None,
    };
    slack_api::ConversationInfo {
        id: String::new(),
        name: String::new(),
        is_private: false,
        is_general: false,
        is_archived: false,
        is_member: Some(false),
        is_im: false,
        is_mpim: false,
        is_org_mandatory: false,
        is_starred: false,
        creator: None,
        user: None,
        created: None,
        topic: note(),
        purpose: note(),
        num_members: None,
    }
}

pub fn row_names(v: &ViewState, section: usize) -> Vec<String> {
    v.sections[section]
        .rows
        .iter()
        .map(|r| r.name.clone())
        .collect()
}

pub fn empty_page() -> HistoryPage {
    HistoryPage {
        messages: vec![],
        has_more: false,
        next_cursor: None,
    }
}
