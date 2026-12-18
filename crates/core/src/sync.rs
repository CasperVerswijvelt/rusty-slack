//! Cache-first sync on its own runtime thread, and the published view.

use crate::demo::{self, DemoSource};
use crate::model::{Model, Thread};
use crate::source::{SessionClient, SlackSource, Source, api_base};
use crate::view::{MessageRow, SidebarSection, ThreadView, ts_num};
use chrono_tz::Tz;
use slack_api::{ConversationCounts, Counts, User, UserBoot};
use slack_auth::{SessionStore, StoredSession};
use slack_store::{
    ConversationKind, ConversationRecord, MessageRecord, ReactionRecord, Store, UserRecord,
    WorkspaceRecord,
};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use tokio::task::JoinSet;

/// Messages fetched and shown per conversation.
const HISTORY_LIMIT: usize = 100;
/// Replies asked for per `conversations.replies` page.
const THREAD_PAGE: u32 = 200;
/// Most replies a thread loads (D31).
const THREAD_CAP: usize = 1000;
/// Most `users.info` requests in flight at once.
const USER_FETCHES: usize = 4;
/// Shown when the Keychain would not give the saved session (denied or failed).
const KEYCHAIN_UNREADABLE: &str = "Could not read your saved Slack session from the Keychain.";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    OpenChannel(String),
    /// Sync again, then refetch the selected conversation.
    Refresh,
    /// Load the page before the oldest shown message, when `has_older`.
    LoadOlder,
    /// Open the thread of the message `ts` in `channel`: its cache first, then all replies.
    OpenThread {
        channel: String,
        ts: String,
    },
    CloseThread,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Status {
    /// Showing cached data (possibly none) while the first sync runs.
    #[default]
    Loading,
    Ready,
    /// Slack is unreachable; showing cached data.
    Offline,
    /// The session is no longer valid.
    SignedOut,
    /// No stored session: sign in. A failed Keychain read is an [`Status::Error`] instead.
    NoSession,
    /// A short plain message for the user: no URL, token or cookie.
    Error(String),
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ViewState {
    pub status: Status,
    pub workspace_name: String,
    pub sections: Vec<SidebarSection>,
    pub selected: Option<String>,
    /// `#name` for channels, the peer names for DMs, empty when nothing is selected.
    pub channel_title: String,
    pub messages: Vec<MessageRow>,
    /// Older messages exist before the first of `messages` (D32).
    pub has_older: bool,
    /// The newest sent message of the signed-in user among `messages`.
    pub last_own_ts: Option<String>,
    /// "Message #name" or "Message <name>"; empty when nothing is selected.
    pub composer_placeholder: String,
    /// The open thread pane.
    pub thread: Option<ThreadView>,
}

struct Shared {
    view: Mutex<Arc<ViewState>>,
    on_change: Box<dyn Fn() + Send + Sync>,
}

impl Shared {
    fn publish(&self, v: ViewState) {
        *self.view.lock().unwrap() = Arc::new(v);
        (self.on_change)();
    }
}

/// Owns the sync thread. Dropping it stops the thread once in-flight calls end.
pub struct Core {
    shared: Arc<Shared>,
    tx: UnboundedSender<Command>,
}

impl Core {
    /// The app's entry. A session syncs into `<data_dir>/cache-<team_id>.sqlite`
    /// (in memory if that file cannot be opened); demo builds its data here,
    /// so the first [`Core::view`] is complete. `on_change` runs on the sync
    /// thread after each publish: it should only wake the UI, which then calls
    /// [`Core::view`].
    pub fn start(
        data_dir: PathBuf,
        source: Source,
        tz: Tz,
        on_change: impl Fn() + Send + Sync + 'static,
    ) -> Core {
        match source {
            Source::Demo { live } => Self::start_demo(live, tz, on_change),
            Source::Session(s) => {
                let store = open_store(&data_dir, &s.team_id);
                let client = session_client(&store, s);
                Self::start_with(store, client, tz, on_change)
            }
        }
    }

    /// The signed-in app's entry. Returns at once with status `Loading`; everything that can
    /// block runs on the sync thread. There the cache of the first team in `sessions` (known
    /// without the Keychain) is published first, then the session is read (which may wait on a
    /// Keychain prompt) and sync starts on the first team that has one; its cache replaces the
    /// preview when that is another team. No session publishes [`Status::NoSession`]; a failed
    /// read publishes an error and reads again on [`Command::Refresh`].
    pub fn launch(
        data_dir: PathBuf,
        sessions: impl SessionStore + Send + 'static,
        tz: Tz,
        on_change: impl Fn() + Send + Sync + 'static,
    ) -> Core {
        let (core, mut rx) = Self::new(ViewState::default(), on_change);
        let shared = core.shared.clone();
        std::thread::Builder::new()
            .name("slack-core".into())
            .spawn(move || {
                let team = sessions.team_ids().ok().and_then(|t| t.into_iter().next());
                let cached = team.map(|t| {
                    let store = open_store(&data_dir, &t);
                    let model = load_cache(&store);
                    if !model.convs.is_empty() {
                        shared.publish(model.view(tz));
                    }
                    (t, store, model)
                });
                // Errors carry no secrets. A failed read is not "no session": signing in again
                // could replace a session that still exists.
                let first = loop {
                    if let Ok(s) = sessions.load_all() {
                        break s.into_iter().next();
                    }
                    let preview = |status| {
                        let mut v = cached.as_ref().map(|c| c.2.view(tz)).unwrap_or_default();
                        v.status = status;
                        v
                    };
                    shared.publish(preview(Status::Error(KEYCHAIN_UNREADABLE.into())));
                    // Only "Try again" reads again; nothing else can run without a session.
                    loop {
                        match rx.blocking_recv() {
                            Some(Command::Refresh) => break,
                            Some(_) => {}
                            None => return,
                        }
                    }
                    shared.publish(preview(Status::Loading));
                };
                let Some(s) = first else {
                    let mut model = cached.map(|c| c.2).unwrap_or_default();
                    model.status = Status::NoSession;
                    return shared.publish(model.view(tz));
                };
                let (store, model) = match cached {
                    Some((t, store, model)) if t == s.team_id => (store, model),
                    previewed => {
                        let store = open_store(&data_dir, &s.team_id);
                        let model = load_cache(&store);
                        // Another team than the preview: show its cache now, not after sync.
                        if previewed.is_some() {
                            shared.publish(model.view(tz));
                        }
                        (store, model)
                    }
                };
                let client = session_client(&store, s);
                run(Ctx::new(store, model, client, shared, tz), rx);
            })
            .expect("spawn sync thread");
        core
    }

    /// Syncs `source` into `store`. The first [`Core::view`] shows the cache
    /// with status `Loading`; `on_change` is not called for it.
    pub fn start_with<S: SlackSource + 'static>(
        store: Store,
        source: S,
        tz: Tz,
        on_change: impl Fn() + Send + Sync + 'static,
    ) -> Core {
        let model = load_cache(&store);
        let (core, rx) = Self::new(model.view(tz), on_change);
        let ctx = Ctx::new(store, model, source, core.shared.clone(), tz);
        std::thread::Builder::new()
            .name("slack-core".into())
            .spawn(move || run(ctx, rx))
            .expect("spawn sync thread");
        core
    }

    /// The demo: an in-memory [`DemoSource`] run by the normal loop (D27). The cache starts
    /// warm with the same data and `#firehose` open in full, so the first view is complete.
    fn start_demo(live: bool, tz: Tz, on_change: impl Fn() + Send + Sync + 'static) -> Core {
        let data = demo::build();
        let store = Store::open_in_memory().expect("in-memory SQLite");
        demo::fill(&store, &data).expect("demo cache");
        let source = DemoSource::new(&data, live);
        let mut model = load_cache(&store);
        model.status = Status::Ready;
        let msgs = store
            .latest_messages(demo::FIREHOSE, usize::MAX)
            .expect("demo cache");
        for u in store
            .users(&authors(&msgs).into_iter().collect::<Vec<_>>())
            .unwrap_or_default()
        {
            model.users.insert(u.id.clone(), u);
        }
        model.open(demo::FIREHOSE.into(), msgs, false);
        // The whole history is shown.
        model.older.on_server = false;
        let (core, rx) = Self::new(model.view(tz), on_change);
        let ctx = Ctx::new(store, model, source, core.shared.clone(), tz);
        std::thread::Builder::new()
            .name("slack-core".into())
            .spawn(move || run(ctx, rx))
            .expect("spawn sync thread");
        core
    }

    fn new(
        first: ViewState,
        on_change: impl Fn() + Send + Sync + 'static,
    ) -> (Core, UnboundedReceiver<Command>) {
        let (tx, rx) = unbounded_channel();
        let shared = Arc::new(Shared {
            view: Mutex::new(Arc::new(first)),
            on_change: Box::new(on_change),
        });
        (Core { shared, tx }, rx)
    }

    /// The latest published state. Cheap: clones an `Arc`.
    pub fn view(&self) -> Arc<ViewState> {
        self.shared.view.lock().unwrap().clone()
    }

    pub fn send(&self, cmd: Command) {
        // Fails only once the sync thread is gone; nothing is left to do then.
        let _ = self.tx.send(cmd);
    }
}

/// A client for `s`, aimed at the team url `auth.test` last gave, else the stored one.
fn session_client(store: &Store, s: StoredSession) -> SessionClient {
    let cached = store.workspace().ok().flatten();
    let api = cached
        .and_then(|w| w.team_url.parse().ok())
        .and_then(|u| api_base(&u))
        .unwrap_or_else(|| {
            let mut api = s.team_url.clone();
            api.set_path("/api/");
            api
        });
    let session = slack_api::Session {
        token: s.token,
        d_cookie: s.d_cookie,
    };
    SessionClient::new(session, api)
}

fn open_store(data_dir: &Path, team_id: &str) -> Store {
    let team: String = team_id
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .collect();
    // A missing directory makes `Store::open` fail, which falls back below.
    let _ = std::fs::create_dir_all(data_dir);
    Store::open(&data_dir.join(format!("cache-{team}.sqlite")))
        .or_else(|_| Store::open_in_memory())
        .expect("in-memory SQLite")
}

/// The cached sidebar. An unreadable cache starts empty; sync refills it.
fn load_cache(store: &Store) -> Model {
    let mut m = Model::default();
    if let Ok(Some(ws)) = store.workspace() {
        m.workspace_name = ws.team_name;
        m.self_id = Some(ws.self_user_id).filter(|id| !id.is_empty());
    }
    m.convs = store.conversations().unwrap_or_default();
    let peers = peers(&m.convs);
    for u in store.users(&peers).unwrap_or_default() {
        m.users.insert(u.id.clone(), u);
    }
    m
}

#[derive(Debug, thiserror::Error)]
enum SyncError {
    #[error(transparent)]
    Api(#[from] slack_api::Error),
    #[error("cache: {0}")]
    Store(#[from] slack_store::Error),
    /// Boot listed conversations, none made it into the sidebar, and some were dropped for lack
    /// of any field this app reads: the reply's shape is unknown. Shown as an error, never as an
    /// empty sidebar.
    #[error("no conversation in the reply could be read")]
    Unreadable,
}

/// The status line text for an error: plain words, no URL or raw error.
fn user_message(e: &SyncError) -> String {
    use slack_api::Error as Api;
    match e {
        SyncError::Api(Api::Http(_)) => "Cannot reach Slack.".into(),
        SyncError::Api(Api::RateLimited { .. }) => {
            "Slack is rate limiting requests. Try again in a minute.".into()
        }
        SyncError::Api(Api::Slack { code }) => {
            let code: String = code
                .chars()
                .filter(|c| c.is_ascii_alphanumeric() || *c == '_')
                .take(60)
                .collect();
            format!("Slack returned an error: {code}")
        }
        SyncError::Api(Api::Decode(_)) => "Slack sent a reply this app cannot read.".into(),
        SyncError::Api(Api::InvalidAuth) => "Your session has ended. Sign in again.".into(),
        SyncError::Store(_) => "The local cache could not be read or written.".into(),
        SyncError::Unreadable => "Slack sent a conversation list this app cannot read.".into(),
    }
}

struct Ctx<S> {
    source: Arc<S>,
    store: Mutex<Store>,
    model: Mutex<Model>,
    shared: Arc<Shared>,
    tz: Tz,
    syncing: AtomicBool,
    /// The last full sync succeeded.
    sync_ok: AtomicBool,
}

impl<S> Ctx<S> {
    /// The selected conversation and its oldest shown ts, when an older page may exist and
    /// none is loading. Marks it loading.
    fn begin_older(&self) -> Option<(String, String)> {
        let mut m = self.model.lock().unwrap();
        if m.older.loading || !m.has_older() {
            return None;
        }
        let id = m.selected.clone()?;
        let oldest = m.messages.first()?.ts.clone();
        m.older.loading = true;
        Some((id, oldest))
    }

    fn new(store: Store, model: Model, source: S, shared: Arc<Shared>, tz: Tz) -> Arc<Self> {
        Arc::new(Ctx {
            source: Arc::new(source),
            store: Mutex::new(store),
            model: Mutex::new(model),
            shared,
            tz,
            syncing: AtomicBool::new(false),
            sync_ok: AtomicBool::new(false),
        })
    }

    fn publish(&self) {
        let v = self.model.lock().unwrap().view(self.tz);
        self.shared.publish(v);
    }

    /// Invalid auth signs out. A transport failure or a rate limit that
    /// outlasted the retry shows the cache as offline, or an error when
    /// nothing is cached. Anything else is an error.
    fn fail(&self, e: SyncError) {
        {
            let mut m = self.model.lock().unwrap();
            m.status = match e {
                SyncError::Api(slack_api::Error::InvalidAuth) => Status::SignedOut,
                SyncError::Api(
                    slack_api::Error::Http(_) | slack_api::Error::RateLimited { .. },
                ) if !m.convs.is_empty() => Status::Offline,
                e => Status::Error(user_message(&e)),
            };
        }
        self.publish();
    }

    /// Loads cached users among `ids` into the model; returns the ids still unknown.
    fn known_users(&self, ids: BTreeSet<String>) -> Result<Vec<String>, SyncError> {
        let mut m = self.model.lock().unwrap();
        let unknown: Vec<String> = ids
            .into_iter()
            .filter(|id| !m.users.contains_key(id))
            .collect();
        if unknown.is_empty() {
            return Ok(unknown);
        }
        for u in self.store.lock().unwrap().users(&unknown)? {
            m.users.insert(u.id.clone(), u);
        }
        Ok(unknown
            .into_iter()
            .filter(|id| !m.users.contains_key(id))
            .collect())
    }

    fn has_conversation(&self, id: &str) -> bool {
        self.model.lock().unwrap().convs.iter().any(|c| c.id == id)
    }

    fn add_users(&self, users: Vec<UserRecord>) -> Result<(), SyncError> {
        self.store.lock().unwrap().put_users(&users)?;
        let mut m = self.model.lock().unwrap();
        for u in users {
            m.users.insert(u.id.clone(), u);
        }
        Ok(())
    }
}

fn run<S: SlackSource + 'static>(ctx: Arc<Ctx<S>>, mut rx: UnboundedReceiver<Command>) {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("tokio runtime");
    rt.block_on(async move {
        tokio::spawn(sync(ctx.clone(), false));
        while let Some(cmd) = rx.recv().await {
            match cmd {
                // Only a row of this sidebar: a click on another team's preview never lands here.
                Command::OpenChannel(id) if !ctx.has_conversation(&id) => continue,
                Command::OpenChannel(id) => tokio::spawn(open_channel(ctx.clone(), id)),
                Command::Refresh => tokio::spawn(sync(ctx.clone(), true)),
                // Checked here, in order, so a burst of requests fetches one page.
                Command::LoadOlder => match ctx.begin_older() {
                    Some((id, oldest)) => tokio::spawn(load_older(ctx.clone(), id, oldest)),
                    None => continue,
                },
                Command::OpenThread { channel, .. } if !ctx.has_conversation(&channel) => continue,
                Command::OpenThread { channel, ts } => {
                    tokio::spawn(open_thread(ctx.clone(), channel, ts))
                }
                Command::CloseThread => {
                    ctx.model.lock().unwrap().thread = None;
                    ctx.publish();
                    continue;
                }
            };
        }
    });
}

async fn sync<S: SlackSource + 'static>(ctx: Arc<Ctx<S>>, refetch_selected: bool) {
    if ctx.syncing.swap(true, Ordering::SeqCst) {
        return;
    }
    let r = sync_inner(&ctx).await;
    ctx.sync_ok.store(r.is_ok(), Ordering::SeqCst);
    ctx.syncing.store(false, Ordering::SeqCst);
    if let Err(e) = r {
        return ctx.fail(e);
    }
    ctx.publish();
    let selected = ctx.model.lock().unwrap().selected.clone();
    if refetch_selected && let Some(id) = selected {
        fetch_history(&ctx, id).await;
    }
}

async fn sync_inner<S: SlackSource + 'static>(ctx: &Ctx<S>) -> Result<(), SyncError> {
    let src = &ctx.source;
    let auth = src.auth_test().await?;
    // Later calls go to the team url `auth.test` gives, if it is Slack's.
    let accepted = api_base(&auth.url);
    if let Some(api) = &accepted {
        src.set_api_base(api.clone());
    }
    let (boot, counts) = tokio::try_join!(src.user_boot(), src.counts())?;
    let (mut convs, unexplained) = merge(&boot, &counts, &auth.user_id);
    if convs.is_empty() && unexplained {
        return Err(SyncError::Unreadable);
    }
    keep_last_read(&mut convs, &ctx.model.lock().unwrap().convs);
    let me = user_record(boot.self_user);
    {
        let store = ctx.store.lock().unwrap();
        let team_url = match accepted {
            Some(_) => auth.url.to_string(),
            None => store.workspace()?.map(|w| w.team_url).unwrap_or_default(),
        };
        store.put_workspace(&WorkspaceRecord {
            team_id: auth.team_id,
            team_name: auth.team.clone(),
            team_url,
            self_user_id: auth.user_id.clone(),
        })?;
        store.replace_conversations(&convs)?;
    }
    let peers = peers(&convs).into_iter().collect();
    {
        let mut m = ctx.model.lock().unwrap();
        m.workspace_name = auth.team;
        m.self_id = Some(auth.user_id);
        m.convs = convs;
    }
    ctx.add_users(vec![me])?;
    let missing = ctx.known_users(peers)?;
    // The sidebar shows now with the peers the cache knows; the rest fill in once fetched.
    ctx.publish();
    let fetched = fetch_users(src, missing).await?;
    ctx.add_users(fetched)?;
    ctx.model.lock().unwrap().status = Status::Ready;
    Ok(())
}

async fn open_channel<S: SlackSource + 'static>(ctx: Arc<Ctx<S>>, id: String) {
    let cached = (|| -> Result<(), SyncError> {
        // Open again: keep what is loaded and the divider, refetch only.
        if ctx.model.lock().unwrap().selected.as_deref() == Some(id.as_str()) {
            return Ok(());
        }
        let (msgs, older) = {
            let store = ctx.store.lock().unwrap();
            let msgs = store.latest_messages(&id, HISTORY_LIMIT)?;
            let older = cached_before(&store, &id, msgs.first())?;
            (msgs, older)
        };
        ctx.known_users(authors(&msgs))?;
        ctx.model.lock().unwrap().open(id.clone(), msgs, older);
        Ok(())
    })();
    match cached {
        Ok(()) => ctx.publish(),
        Err(e) => return ctx.fail(e),
    }
    if fetch_history(&ctx, id).await {
        sync(ctx, false).await;
    }
}

/// Fetches the latest messages and their unknown authors, drops cached
/// messages Slack no longer has, then publishes. Returns true when the fetch
/// worked but the last full sync did not: the caller should sync again.
async fn fetch_history<S: SlackSource + 'static>(ctx: &Ctx<S>, id: String) -> bool {
    let r = async {
        let page = ctx
            .source
            .conversation_history(&id, HISTORY_LIMIT as u32, None)
            .await?;
        let recs = records(&id, page.messages);
        // The page covers everything from its oldest message on, or the
        // whole history when there is no more.
        let oldest = recs.first();
        let cached_older = {
            let store = ctx.store.lock().unwrap();
            if !page.has_more || oldest.is_some() {
                let from = oldest.map(|m| m.ts.as_str()).filter(|_| page.has_more);
                store.replace_messages(&id, &recs, from)?;
            }
            cached_before(&store, &id, oldest)?
        };
        let missing = ctx.known_users(authors(&recs))?;
        let fetched = fetch_users(&ctx.source, missing).await?;
        ctx.add_users(fetched)?;
        let mut m = ctx.model.lock().unwrap();
        if m.selected.as_deref() == Some(id.as_str()) {
            m.merge_latest(recs, page.has_more, cached_older);
        }
        let resync = !ctx.sync_ok.load(Ordering::SeqCst);
        if !resync && matches!(m.status, Status::Offline | Status::Error(_)) {
            m.status = Status::Ready;
        }
        Ok::<bool, SyncError>(resync)
    }
    .await;
    match r {
        Ok(resync) => {
            ctx.publish();
            resync
        }
        Err(e) => {
            ctx.fail(e);
            false
        }
    }
}

/// The page before `oldest`, the oldest shown message: from Slack, else (offline) from the
/// cache. Prepended only while the shown rows still start there.
async fn load_older<S: SlackSource + 'static>(ctx: Arc<Ctx<S>>, id: String, oldest: String) {
    let r = older_page(&ctx, &id, &oldest).await;
    {
        let mut m = ctx.model.lock().unwrap();
        if m.selected.as_deref() == Some(id.as_str()) {
            m.older.loading = false;
        }
    }
    match r {
        Ok(()) => ctx.publish(),
        Err(e) => ctx.fail(e),
    }
}

async fn older_page<S: SlackSource + 'static>(
    ctx: &Ctx<S>,
    id: &str,
    oldest: &str,
) -> Result<(), SyncError> {
    let limit = HISTORY_LIMIT as u32;
    let page = match ctx.source.history_before(id, oldest, limit).await {
        Ok(page) => page,
        Err(e) => {
            // Show what the cache has; Slack is not asked again until the conversation reopens.
            let (recs, cached_older) = {
                let store = ctx.store.lock().unwrap();
                let recs = store.messages_before(id, oldest, HISTORY_LIMIT)?;
                let cached_older = cached_before(&store, id, recs.first())?;
                (recs, cached_older)
            };
            ctx.known_users(authors(&recs))?;
            let mut m = ctx.model.lock().unwrap();
            if m.selected.as_deref() == Some(id) {
                m.older.on_server = false;
                if m.prepend(oldest, recs) {
                    m.older.cached = cached_older;
                }
            }
            return Err(e.into());
        }
    };
    let recs = records(id, page.messages);
    let more = page.has_more && !recs.is_empty();
    let cached_older = {
        let store = ctx.store.lock().unwrap();
        // Without more, the page reaches the start: nothing older stays cached.
        let from = recs.first().filter(|_| more).map_or("0", |m| m.ts.as_str());
        store.replace_range(id, &recs, from, oldest)?;
        more && cached_before(&store, id, recs.first())?
    };
    let missing = ctx.known_users(authors(&recs))?;
    let fetched = fetch_users(&ctx.source, missing).await?;
    ctx.add_users(fetched)?;
    let mut m = ctx.model.lock().unwrap();
    if m.selected.as_deref() == Some(id) && m.prepend(oldest, recs) {
        m.older.on_server = more;
        m.older.cached = cached_older;
    }
    Ok(())
}

/// Shows the cached thread, then fetches all of it (D31) and stores it (D30).
async fn open_thread<S: SlackSource + 'static>(ctx: Arc<Ctx<S>>, channel: String, ts: String) {
    let cached = (|| -> Result<(), SyncError> {
        let msgs = ctx.store.lock().unwrap().thread_messages(&channel, &ts)?;
        ctx.known_users(authors(&msgs))?;
        ctx.model.lock().unwrap().thread = Some(Thread {
            channel: channel.clone(),
            root_ts: ts.clone(),
            messages: msgs,
        });
        Ok(())
    })();
    if let Err(e) = cached {
        return ctx.fail(e);
    }
    ctx.publish();
    match fetch_thread(&ctx, &channel, &ts).await {
        Ok(()) => ctx.publish(),
        Err(e) => ctx.fail(e),
    }
}

async fn fetch_thread<S: SlackSource + 'static>(
    ctx: &Ctx<S>,
    channel: &str,
    ts: &str,
) -> Result<(), SyncError> {
    let mut msgs = Vec::new();
    let mut seen = HashSet::new();
    let mut replies = 0;
    let mut cursor: Option<String> = None;
    loop {
        let page = ctx
            .source
            .replies(channel, ts, THREAD_PAGE, cursor.as_deref())
            .await?;
        // Every page starts with the parent.
        for m in page.messages {
            if seen.insert(m.ts.clone()) {
                replies += usize::from(m.ts != ts);
                msgs.push(m);
            }
        }
        match page.next_cursor {
            Some(next) if page.has_more && replies < THREAD_CAP => cursor = Some(next),
            _ => break,
        }
    }
    let mut recs = records(channel, msgs);
    let mut kept = 0;
    recs.retain(|m| {
        let reply = m.ts != ts;
        kept += usize::from(reply);
        !reply || kept <= THREAD_CAP
    });
    ctx.store
        .lock()
        .unwrap()
        .replace_thread(channel, ts, &recs)?;
    let missing = ctx.known_users(authors(&recs))?;
    let fetched = fetch_users(&ctx.source, missing).await?;
    ctx.add_users(fetched)?;
    let mut m = ctx.model.lock().unwrap();
    if let Some(t) = m.thread.as_mut().filter(|t| t.is(channel, ts)) {
        t.messages = recs;
    }
    Ok(())
}

/// Whether the cache holds top-level messages of `id` older than `first`.
fn cached_before(
    store: &Store,
    id: &str,
    first: Option<&MessageRecord>,
) -> Result<bool, SyncError> {
    Ok(match first {
        Some(m) => !store.messages_before(id, &m.ts, 1)?.is_empty(),
        None => false,
    })
}

/// Records of a fetched page, oldest first.
fn records(channel: &str, msgs: Vec<slack_api::Message>) -> Vec<MessageRecord> {
    let mut recs: Vec<MessageRecord> = msgs
        .into_iter()
        .map(|m| MessageRecord {
            channel: channel.to_string(),
            ts: m.ts,
            user: m.user,
            text: m.text,
            edited: m.edited,
            reply_count: m.reply_count,
            subtype: m.subtype,
            author_name: m.username.or(m.bot_id),
            thread_ts: m.thread_ts,
            latest_reply: m.latest_reply,
            reactions: m
                .reactions
                .into_iter()
                .map(|r| ReactionRecord {
                    name: r.name,
                    count: r.count,
                    users: r.users,
                })
                .collect(),
        })
        .collect();
    recs.sort_by_key(|m| ts_num(&m.ts));
    recs
}

/// `users.info` for each id, at most [`USER_FETCHES`] in flight. A user that
/// cannot be fetched is skipped (shown by id); invalid auth stops everything.
async fn fetch_users<S: SlackSource + 'static>(
    src: &Arc<S>,
    ids: Vec<String>,
) -> slack_api::Result<Vec<UserRecord>> {
    let mut ids = ids.into_iter();
    let mut set = JoinSet::new();
    let mut out = Vec::new();
    loop {
        while set.len() < USER_FETCHES {
            let Some(id) = ids.next() else { break };
            let src = src.clone();
            set.spawn(async move { src.user_info(&id).await });
        }
        let Some(done) = set.join_next().await else {
            return Ok(out);
        };
        match done.expect("users.info task panicked") {
            Ok(u) => out.push(user_record(u)),
            Err(slack_api::Error::InvalidAuth) => return Err(slack_api::Error::InvalidAuth),
            Err(_) => {}
        }
    }
}

fn user_record(u: User) -> UserRecord {
    UserRecord {
        id: u.id,
        name: u.name,
        real_name: u.real_name.unwrap_or_default(),
        display_name: u.display_name.unwrap_or_default(),
    }
}

fn authors(msgs: &[MessageRecord]) -> BTreeSet<String> {
    msgs.iter().filter_map(|m| m.user.clone()).collect()
}

/// DM peers and group DM members.
fn peers(convs: &[ConversationRecord]) -> Vec<String> {
    let ids: BTreeSet<&String> = convs
        .iter()
        .flat_map(|c| c.dm_peer.iter().chain(&c.mpim_members))
        .collect();
    ids.into_iter().cloned().collect()
}

/// Sidebar conversations from boot and counts: member channels, plus DMs and
/// group DMs that are open or unread; nothing archived. A DM is open when boot's
/// `is_open` list names it or its own `is_open` is true; with neither known, all
/// show. Unread state and latest ts come from counts (boot's `latest` is unreliable).
///
/// Also returns whether a conversation was dropped without an explicit reason (`is_member`
/// false, archived, or closed by its own `is_open` or boot's open list): a sign of a reply
/// shape this app does not know.
fn merge(boot: &UserBoot, counts: &Counts, self_id: &str) -> (Vec<ConversationRecord>, bool) {
    let counts: HashMap<&str, &ConversationCounts> =
        counts.all().map(|c| (c.id.as_str(), c)).collect();
    let open: HashSet<&str> = boot.is_open.iter().map(String::as_str).collect();
    let dms = || boot.ims.iter().chain(&boot.mpims);
    let open_known = !open.is_empty() || dms().any(|c| c.is_open.is_some());
    let unread = |id: &str| counts.get(id).is_some_and(|n| n.has_unreads);
    let mut unexplained = false;
    let channels = boot
        .channels
        .iter()
        .filter(|c| c.is_member && !c.is_archived);
    let dms = dms().filter(|c| {
        let is_open = open.contains(c.id.as_str()) || c.is_open == Some(true);
        let keep = !c.is_archived && (!open_known || is_open || unread(&c.id));
        let closed = c.is_open == Some(false) || !open.is_empty();
        if !keep && !c.is_archived && !closed {
            unexplained = true;
        }
        keep
    });
    let convs = channels
        .chain(dms)
        .map(|c| {
            let n = counts.get(c.id.as_str());
            let kind = match c.kind {
                slack_api::ConversationKind::Channel => ConversationKind::Channel,
                slack_api::ConversationKind::Im => ConversationKind::Im,
                slack_api::ConversationKind::Mpim => ConversationKind::Mpim,
            };
            ConversationRecord {
                id: c.id.clone(),
                name: c.name.clone(),
                kind,
                is_private: c.is_private,
                unread: n.is_some_and(|n| n.has_unreads),
                mentions: n.map_or(0, |n| n.mention_count),
                latest_ts: n.and_then(|n| n.latest.clone()),
                dm_peer: c.user.clone(),
                mpim_members: if kind == ConversationKind::Mpim {
                    c.members
                        .iter()
                        .filter(|m| *m != self_id)
                        .cloned()
                        .collect()
                } else {
                    Vec::new()
                },
                last_read: n
                    .and_then(|n| n.last_read.clone())
                    .or_else(|| c.last_read.clone()),
            }
        })
        .collect();
    (convs, unexplained)
}

/// Keeps the known read cursor of conversations for which Slack gave none.
fn keep_last_read(convs: &mut [ConversationRecord], known: &[ConversationRecord]) {
    let known: HashMap<&str, &String> = known
        .iter()
        .filter_map(|c| Some((c.id.as_str(), c.last_read.as_ref()?)))
        .collect();
    for c in convs.iter_mut().filter(|c| c.last_read.is_none()) {
        c.last_read = known.get(c.id.as_str()).map(|ts| (*ts).clone());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn error_messages_are_plain_words() {
        let rate = SyncError::Api(slack_api::Error::RateLimited {
            retry_after: std::time::Duration::from_secs(5),
        });
        assert_eq!(
            user_message(&rate),
            "Slack is rate limiting requests. Try again in a minute."
        );
        let odd = SyncError::Api(slack_api::Error::Slack {
            code: "bad <https://x.example/?a=1>".into(),
        });
        assert_eq!(
            user_message(&odd),
            "Slack returned an error: badhttpsxexamplea1"
        );
        let cache = SyncError::Store(slack_store::Error::Corrupt("row"));
        assert_eq!(
            user_message(&cache),
            "The local cache could not be read or written."
        );
    }
}
