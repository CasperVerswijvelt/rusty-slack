//! The sync thread: its context, the command loop and the sync itself.

use super::history::{fetch_history, load_older, open_channel, open_thread};
use super::launch::Forget;
use super::users::{drop_token, fetch_users, keep_last_read, merge, open_dms, peers, user_record};
use super::writes::{delete, edit, mark, mark_after_delay, now_ts, post, toggle_reaction};
use super::{Command, FlushTicket, MEMORY_CACHE, Shared, Status};
use super::{activity, channels, files, later, read_marks, sections, views};
use crate::compose::encode_outgoing;
use crate::custom_emoji::CustomEmoji;
use crate::demo;
use crate::drafts::{self, Drafts, Unsaved, composer_key};
use crate::media::{self, MediaCache};
use crate::model::Model;
use crate::nav::NavTarget;
use crate::notify::Notification;
use crate::realtime;
use crate::search_state;
use crate::source::{SlackSource, api_base};
use crate::user_refresh::{self, UserRefresh};
use crate::views::ViewKind;
use crate::{presence, typing, window};
use chrono_tz::Tz;
use slack_api::{GatewaySender, OutFrame};
use slack_store::{MessageRecord, Store, UserRecord, WorkspaceRecord};
use std::collections::BTreeSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use tokio::sync::mpsc::UnboundedReceiver;
use tokio::sync::watch;

#[derive(Debug, thiserror::Error)]
pub(crate) enum SyncError {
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
pub(super) fn user_message(e: &SyncError) -> String {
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
        SyncError::Api(Api::Unsupported) => "This is not available here.".into(),
        SyncError::Store(_) => "The local cache could not be read or written.".into(),
        SyncError::Unreadable => "Slack sent a conversation list this app cannot read.".into(),
    }
}

pub(crate) struct Ctx<S> {
    pub source: Arc<S>,
    pub store: Mutex<Store>,
    pub model: Mutex<Model>,
    /// Lock order: `drafts`, then [`Unsaved::lock_disk`], then `store` or `model`.
    pub drafts: Mutex<Drafts>,
    pub(super) shared: Arc<Shared>,
    tz: Tz,
    syncing: AtomicBool,
    /// A sync was asked for while one ran: another follows it ([`sync_fresh`]).
    sync_again: AtomicBool,
    /// A Refresh came while a sync ran: the next run refetches the open conversation (#25).
    refetch_again: AtomicBool,
    /// The last full sync succeeded.
    pub(super) sync_ok: AtomicBool,
    /// The realtime stream was asked for (once per core).
    realtime_started: AtomicBool,
    /// `emoji.list` was fetched this launch.
    emoji_fetched: AtomicBool,
    /// Set on sign-out: the realtime stream stops.
    pub stop: watch::Sender<bool>,
    /// The cache is in memory (its file could not be opened) and that was not shown yet.
    pub(super) in_memory: AtomicBool,
    /// Run by [`Command::SignOut`]: deletes the team's files and saved session.
    pub(super) forget: Mutex<Option<Forget>>,
    /// Writes frames to the live connection, while the realtime stream runs.
    pub gateway: Mutex<Option<GatewaySender>>,
    /// Users fresh this run and the background refetch queue (#2).
    pub user_refresh: UserRefresh,
}

impl<S> Ctx<S> {
    /// The selected conversation and its oldest shown ts, when an older page may exist and
    /// none is loading. Marks it loading.
    /// The open conversation, its oldest shown message, and whether its rows are a jumped
    /// window (not backed by the cache).
    fn begin_older(&self) -> Option<(String, String, bool)> {
        let mut m = self.model.lock().unwrap();
        if m.older.loading || !m.has_older() {
            return None;
        }
        let id = m.selected.clone()?;
        let oldest = m.messages.first()?.ts.clone();
        m.older.loading = true;
        Some((id, oldest, m.window.active))
    }

    pub(super) fn new(
        store: Store,
        model: Model,
        source: S,
        shared: Arc<Shared>,
        tz: Tz,
    ) -> Arc<Self> {
        // `None` in memory (demo, a cache file that could not be opened).
        shared.unsaved.set_path(store.path());
        Arc::new(Ctx {
            source: Arc::new(source),
            store: Mutex::new(store),
            model: Mutex::new(model),
            drafts: Mutex::default(),
            shared,
            tz,
            syncing: AtomicBool::new(false),
            sync_again: AtomicBool::new(false),
            refetch_again: AtomicBool::new(false),
            sync_ok: AtomicBool::new(false),
            realtime_started: AtomicBool::new(false),
            emoji_fetched: AtomicBool::new(false),
            stop: watch::Sender::new(false),
            in_memory: AtomicBool::new(false),
            forget: Mutex::default(),
            gateway: Mutex::default(),
            user_refresh: UserRefresh::default(),
        })
    }

    /// Queues `frame` for the live connection; false without one.
    pub fn send_frame(&self, frame: OutFrame) -> bool {
        self.gateway
            .lock()
            .unwrap()
            .as_ref()
            .is_some_and(|g| g.send(frame))
    }

    pub fn publish(&self) {
        let v = {
            let mut m = self.model.lock().unwrap();
            // A task still in flight at sign-out must not bring the workspace back.
            if self.shared.signed_out.load(Ordering::SeqCst) {
                m.status = Status::SignedOut { by_user: true };
            }
            m.view(self.tz)
        };
        self.shared.publish(v);
    }

    /// [`Command::SignOut`]: stops the live connection, closes the cache file before
    /// [`Ctx::forget`] deletes it, then publishes the signed-out state.
    async fn sign_out(&self) {
        self.shared.sign_out();
        self.stop.send_replace(true);
        *self.store.lock().unwrap() = Store::open_in_memory().expect("in-memory SQLite");
        let forget = self.forget.lock().unwrap().take();
        if let Some(forget) = forget {
            // Keychain and file calls block.
            let _ = tokio::task::spawn_blocking(forget).await;
        }
        {
            let mut m = self.model.lock().unwrap();
            m.connecting_banner = false;
            m.link_gen += 1;
        }
        self.publish();
    }

    pub fn media(&self) -> &MediaCache {
        &self.shared.media
    }

    pub(crate) fn unsaved(&self) -> &Unsaved {
        &self.shared.unsaved
    }

    /// Queues `n` for the app and wakes it.
    pub fn notify(&self, n: Notification) {
        self.shared.notifications.lock().unwrap().push(n);
        self.wake();
    }

    /// Wakes the UI without a new view.
    pub fn wake(&self) {
        (self.shared.on_change)();
    }

    /// Invalid auth signs out. A transport failure or a rate limit that
    /// outlasted the retry shows the cache as offline, or an error when
    /// nothing is cached. Anything else is an error.
    /// Signing out also stops the realtime stream and its banner.
    pub fn fail(&self, e: SyncError) {
        {
            let mut m = self.model.lock().unwrap();
            m.status = match e {
                SyncError::Api(slack_api::Error::InvalidAuth) => {
                    Status::SignedOut { by_user: false }
                }
                SyncError::Api(
                    slack_api::Error::Http(_) | slack_api::Error::RateLimited { .. },
                ) if !m.convs.is_empty() => Status::Offline,
                e => Status::Error(user_message(&e)),
            };
            if matches!(m.status, Status::SignedOut { .. }) {
                self.stop.send_replace(true);
                m.connecting_banner = false;
                m.link_gen += 1;
            }
        }
        self.publish();
    }

    /// Loads cached users among `ids` into the model and queues them for their once-per-run
    /// refetch; returns the ids still unknown.
    pub fn known_users(&self, ids: BTreeSet<String>) -> Result<Vec<String>, SyncError> {
        let mut m = self.model.lock().unwrap();
        let unknown: Vec<String> = ids
            .iter()
            .filter(|id| !m.users.contains_key(id))
            .cloned()
            .collect();
        if !unknown.is_empty() {
            for u in self.store.lock().unwrap().users(&unknown)? {
                m.users.insert(u.id.clone(), u);
            }
        }
        self.user_refresh
            .need(ids.iter().filter(|id| m.users.contains_key(id)));
        Ok(unknown
            .into_iter()
            .filter(|id| !m.users.contains_key(id))
            .collect())
    }

    /// In the sidebar, or open from a jump though the sidebar lacks it.
    pub(super) fn has_conversation(&self, id: &str) -> bool {
        let m = self.model.lock().unwrap();
        m.convs.iter().any(|c| c.id == id) || m.window.visiting.as_ref().is_some_and(|v| v.id == id)
    }

    /// Stores a message Slack confirmed a change of, then publishes.
    pub(super) fn store_message(&self, rec: Option<MessageRecord>) {
        let stored = match &rec {
            Some(rec) => self
                .store
                .lock()
                .unwrap()
                .put_messages(&rec.channel, std::slice::from_ref(rec)),
            None => Ok(()),
        };
        match stored {
            Ok(()) => self.publish(),
            Err(e) => self.fail(e.into()),
        }
    }

    pub fn add_users(&self, users: Vec<UserRecord>) -> Result<(), SyncError> {
        self.store.lock().unwrap().put_users(&users)?;
        self.user_refresh.fresh(users.iter().map(|u| &u.id));
        let mut m = self.model.lock().unwrap();
        for u in users {
            m.users.insert(u.id.clone(), u);
        }
        Ok(())
    }

    /// Stores those of `users` that differ from the model; returns whether any did.
    pub fn update_users(&self, users: Vec<UserRecord>) -> Result<bool, SyncError> {
        let changed: Vec<UserRecord> = {
            let m = self.model.lock().unwrap();
            users
                .into_iter()
                .filter(|u| m.users.get(&u.id) != Some(u))
                .collect()
        };
        let any = !changed.is_empty();
        self.add_users(changed)?;
        Ok(any)
    }
}

pub(super) fn run<S: SlackSource + 'static>(ctx: Arc<Ctx<S>>, rx: UnboundedReceiver<Command>) {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("tokio runtime");
    rt.block_on(serve(ctx, rx));
}

/// Syncs, then handles commands in order until the [`Core`] is dropped. Model changes a
/// command makes at once happen here; Slack calls run in their own tasks.
pub(super) async fn serve<S: SlackSource + 'static>(
    ctx: Arc<Ctx<S>>,
    mut rx: UnboundedReceiver<Command>,
) {
    // The cache knows the team: connect now, so an offline start keeps retrying.
    start_realtime(&ctx);
    if ctx.source.demo_live() {
        tokio::spawn(demo::ticker(ctx.clone()));
    }
    tokio::spawn(user_refresh::run(ctx.clone()));
    tokio::spawn(later::minute_ticks(ctx.clone()));
    tokio::spawn(sync(ctx.clone(), false));
    while let Some(cmd) = rx.recv().await {
        match cmd {
            Command::OpenChannel(id) => {
                open_recorded(&ctx, id);
            }
            Command::Back | Command::Forward => {
                match read_marks::step(&ctx, cmd == Command::Forward) {
                    Some((NavTarget::Conversation(id), side)) if ctx.has_conversation(&id) => {
                        views::restore_side(&ctx, side);
                        open(&ctx, id)
                    }
                    Some((NavTarget::View(kind), side)) => {
                        // A pane view comes back over the side list it covered.
                        if !kind.is_side_list() && kind != ViewKind::Home {
                            views::restore_side(&ctx, side);
                        }
                        views::show(&ctx, kind)
                    }
                    _ => ctx.publish(),
                }
            }
            Command::OpenView(_)
            | Command::MarkGroupRead { .. }
            | Command::LoadMoreThreads
            | Command::OpenThreadFromView { .. } => views::handle(&ctx, cmd),
            Command::LoadMoreActivity
            | Command::ActivityMarkRead { .. }
            | Command::ActivityClear { .. }
            | Command::OpenActivityItem { .. } => activity::handle(&ctx, cmd),
            Command::SaveMessage { .. }
            | Command::UnsaveMessage { .. }
            | Command::SetDue { .. }
            | Command::CompleteSaved { .. }
            | Command::UncompleteSaved { .. }
            | Command::OpenSavedItem { .. } => later::handle(&ctx, cmd),
            Command::DownloadViewFile { id } => files::download(&ctx, id),
            Command::BrowseChannels { .. }
            | Command::CloseBrowser
            | Command::Join { .. }
            | Command::Leave { .. }
            | Command::CreateChannel { .. }
            | Command::CloseCreateChannel
            | Command::PeopleSearch { .. }
            | Command::OpenDm { .. }
            | Command::OpenDmAndSend { .. } => channels::handle(&ctx, cmd),
            // A sync already running runs once more, refetching then (#25).
            Command::Refresh => {
                ctx.refetch_again.store(true, Ordering::SeqCst);
                ctx.sync_again.store(true, Ordering::SeqCst);
                tokio::spawn(sync(ctx.clone(), false));
            }
            Command::MarkUnread { channel, ts } => read_marks::mark_unread(&ctx, channel, ts),
            Command::MarkAllRead => read_marks::mark_all_read(&ctx),
            Command::UndoMarkAllRead => read_marks::undo_mark_all_read(&ctx),
            // Checked here, in order, so a burst of requests fetches one page.
            Command::LoadOlder => {
                if let Some((id, oldest, detached)) = ctx.begin_older() {
                    tokio::spawn(load_older(ctx.clone(), id, oldest, detached));
                }
            }
            Command::OpenThread { channel, .. } if !ctx.has_conversation(&channel) => {}
            Command::OpenThread { channel, ts } => open_thread_pane(&ctx, channel, ts),
            Command::CloseThread => {
                let mut m = ctx.model.lock().unwrap();
                m.thread = None;
                m.window.thread_highlight = None;
                drop(m);
                ctx.publish();
            }
            Command::Send { channel, .. } if !ctx.has_conversation(&channel) => {}
            Command::Send {
                channel,
                thread_ts,
                text,
                broadcast,
            } => send_text(&ctx, channel, thread_ts, &text, broadcast),
            Command::RetrySend { local_id } => {
                let retry = ctx
                    .model
                    .lock()
                    .unwrap()
                    .local_mut(local_id)
                    .filter(|l| l.failed)
                    .map(|l| l.failed = false)
                    .is_some();
                if retry {
                    ctx.publish();
                    tokio::spawn(post(ctx.clone(), local_id));
                }
            }
            Command::DiscardFailed { local_id } => {
                let mut m = ctx.model.lock().unwrap();
                let before = m.local.len();
                m.local.retain(|l| l.id != local_id || !l.failed);
                let changed = m.local.len() != before;
                drop(m);
                if changed {
                    ctx.publish();
                }
            }
            Command::Edit { channel, ts, text } => edit(&ctx, channel, ts, text),
            Command::Delete { channel, ts } => delete(&ctx, channel, ts),
            Command::ToggleReaction { channel, ts, name } => {
                toggle_reaction(&ctx, channel, ts, name)
            }
            Command::MarkRead { channel } => {
                let ts = {
                    let mut m = ctx.model.lock().unwrap();
                    if m.pending_mark.as_ref().is_some_and(|p| p.0 == channel) {
                        m.pending_mark = None;
                    }
                    // Esc ends a mark unread's hold.
                    m.reads.held.remove(&channel);
                    m.latest(&channel).filter(|ts| m.needs_mark(&channel, ts))
                };
                if let Some(ts) = ts {
                    mark(&ctx, channel, ts);
                }
            }
            Command::LoadMedia(key) => media::request(&ctx, key),
            Command::SaveDraft { key, text } => drafts::save(&ctx, key, text),
            Command::FlushDrafts(FlushTicket(ticket)) => {
                drafts::flush(&ctx);
                ctx.shared.flushed(ticket);
            }
            Command::Download {
                channel,
                ts,
                file_id,
            } => media::download(&ctx, channel, ts, file_id),
            Command::WindowFocus(focused) => {
                ctx.model.lock().unwrap().unfocused = !focused;
            }
            Command::Typing { channel, .. } if !ctx.has_conversation(&channel) => {}
            Command::Typing { channel, thread_ts } => typing::typing_out(&ctx, channel, thread_ts),
            Command::SignOut => return ctx.sign_out().await,
            Command::Search { query, page } => search_state::search(&ctx, query, page),
            Command::CloseSearch => {
                search_state::close(&mut ctx.model.lock().unwrap());
                ctx.publish();
            }
            Command::JumpToMessage {
                channel,
                ts,
                thread_ts,
            } => views::jump_to(&ctx, channel, ts, thread_ts),
            Command::LoadNewer { channel } => window::load_newer(&ctx, channel),
            Command::CreateSection { name, with_channel } => {
                sections::create(&ctx, name, with_channel)
            }
            Command::RenameSection { id, name } => sections::rename(&ctx, id, name),
            Command::DeleteSection { id } => sections::delete(&ctx, id),
            Command::MoveToSection { channel, section } => {
                sections::move_to(&ctx, channel, section)
            }
            Command::SetStarred { channel, starred } => {
                sections::set_starred(&ctx, channel, starred)
            }
            Command::SetCollapsed { section, collapsed } => {
                sections::set_collapsed(&ctx, section, collapsed)
            }
            Command::SetAllCollapsed(collapsed) => sections::set_all_collapsed(&ctx, collapsed),
            Command::SetSort(sort) => sections::set_sort(&ctx, sort),
            Command::HighlightSeen { pane } => {
                if window::seen(&mut ctx.model.lock().unwrap(), pane) {
                    ctx.publish();
                }
            }
            #[cfg(feature = "test-support")]
            Command::DemoTick => {
                let open = ctx.model.lock().unwrap().selected.clone();
                ctx.source.demo_tick(open.as_deref());
            }
            Command::ScrolledAway { channel } => {
                ctx.model.lock().unwrap().scrolled_away(&channel);
            }
            Command::ViewedLatest { channel } => {
                let ts = {
                    let mut m = ctx.model.lock().unwrap();
                    // Newer messages are not loaded: none of them is seen. Marked unread:
                    // read only once opened again (D12).
                    // A view hides it: not seen.
                    let hidden = m.views.shown.is_some();
                    if hidden || m.jumped(&channel) || m.auto_read_held(&channel) {
                        continue;
                    }
                    let latest = (m.selected.as_deref() == Some(channel.as_str()))
                        .then(|| m.latest(&channel))
                        .flatten();
                    m.viewed = latest.clone().map(|ts| (channel.clone(), ts));
                    let ts = latest.filter(|ts| m.needs_mark(&channel, ts));
                    let key = ts.map(|ts| (channel, ts));
                    // Once per new latest: a mark already waiting for it is not restarted.
                    if key.is_none() || m.pending_mark == key {
                        continue;
                    }
                    m.pending_mark = key.clone();
                    key
                };
                if let Some((channel, ts)) = ts {
                    tokio::spawn(mark_after_delay(ctx.clone(), channel, ts));
                }
            }
        }
    }
}

/// [`Command::Send`] of a conversation this sidebar has: the local message shows at once and
/// posts in the background. Blank text is ignored.
pub(super) fn send_text<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    channel: String,
    thread_ts: Option<String>,
    text: &str,
    broadcast: bool,
) {
    let Some(text) = encode_outgoing(text) else {
        return;
    };
    let draft = ctx
        .drafts
        .lock()
        .unwrap()
        .generation(&composer_key(&channel, thread_ts.as_deref()));
    let id =
        ctx.model
            .lock()
            .unwrap()
            .add_local(channel, thread_ts, text, broadcast, now_ts(), draft);
    ctx.publish();
    tokio::spawn(post(ctx.clone(), id));
}

/// [`Command::OpenChannel`]: records and opens `id`; false when this sidebar lacks it.
pub(super) fn open_recorded<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, id: String) -> bool {
    // Only a row of this sidebar: a click on another team's preview never lands here.
    if !ctx.has_conversation(&id) {
        return false;
    }
    ctx.model
        .lock()
        .unwrap()
        .record(NavTarget::Conversation(id.clone()));
    open(ctx, id);
    true
}

/// [`Command::OpenThread`] of a conversation this sidebar has.
pub(super) fn open_thread_pane<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    channel: String,
    ts: String,
) {
    // Another thread than the open one has no reply to flash.
    let seq = {
        let mut m = ctx.model.lock().unwrap();
        if !m.thread.as_ref().is_some_and(|t| t.is(&channel, &ts)) {
            m.window.thread_highlight = None;
        }
        m.thread_seq += 1;
        m.thread_seq
    };
    tokio::spawn(open_thread(ctx.clone(), channel, ts, seq));
}

/// Opens conversation `id`, leaving the search results and any pane view. A side list stays.
fn open<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, id: String) {
    let search = {
        let mut m = ctx.model.lock().unwrap();
        views::close(&mut m);
        m.search.is_some()
    };
    if search {
        search_state::close(&mut ctx.model.lock().unwrap());
        ctx.publish();
    }
    drafts::opened(ctx, &id);
    tokio::spawn(open_channel(ctx.clone(), id));
}

/// Asks the source for live events once the team is known, unless signed out.
fn start_realtime<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>) {
    let Some(team) = ctx.model.lock().unwrap().team_id.clone() else {
        return;
    };
    if *ctx.stop.borrow() || ctx.realtime_started.swap(true, Ordering::SeqCst) {
        return;
    }
    if let Some(rt) = ctx.source.realtime(&team) {
        tokio::spawn(realtime::run(ctx.clone(), rt));
    }
}

/// A sync for an event that needs Slack's newer lists (a new or reopened DM): one already
/// running started too early, so another follows it.
pub(crate) async fn sync_fresh<S: SlackSource + 'static>(ctx: Arc<Ctx<S>>) {
    // Set before the try: a sync that ends after it sees the flag, else this one runs.
    ctx.sync_again.store(true, Ordering::SeqCst);
    sync(ctx, false).await;
}

pub(crate) async fn sync<S: SlackSource + 'static>(ctx: Arc<Ctx<S>>, mut refetch_selected: bool) {
    loop {
        if ctx.syncing.swap(true, Ordering::SeqCst) {
            return;
        }
        // This sync answers every ask made before it started.
        ctx.sync_again.store(false, Ordering::SeqCst);
        refetch_selected |= ctx.refetch_again.swap(false, Ordering::SeqCst);
        let r = sync_inner(&ctx).await;
        ctx.sync_ok.store(r.is_ok(), Ordering::SeqCst);
        ctx.syncing.store(false, Ordering::SeqCst);
        if let Err(e) = r {
            ctx.fail(e);
            // An ask made during the failed run still runs, with its refetch (#30); a
            // failure alone never retries, and a signed out session stops.
            if *ctx.stop.borrow() || !ctx.sync_again.load(Ordering::SeqCst) {
                return;
            }
            continue;
        }
        start_realtime(&ctx);
        activity::after_sync(&ctx);
        later::after_sync(&ctx);
        ctx.publish();
        let selected = ctx.model.lock().unwrap().selected.clone();
        if refetch_selected && let Some(id) = selected {
            fetch_history(&ctx, id).await;
        }
        if !ctx.sync_again.load(Ordering::SeqCst) {
            return;
        }
        refetch_selected = false;
    }
}

async fn sync_inner<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>) -> Result<(), SyncError> {
    let src = &ctx.source;
    let auth = src.auth_test().await?;
    // Later calls go to the team url `auth.test` gives, if it is Slack's.
    let accepted = api_base(&auth.url);
    if let Some(api) = &accepted {
        src.set_api_base(api.clone());
    }
    // Off the critical path: the sidebar does not wait for it, a failed sync does not drop it.
    tokio::spawn(refresh_emoji(ctx.clone()));
    let (mute_gen, hidden_gen, sort_gen, since) = {
        let m = ctx.model.lock().unwrap();
        (m.mute_gen, m.hidden_gen, m.sort_gen, m.reads.generation)
    };
    // Sections load alongside; their failure never fails the sync.
    let (boot_counts, sections) = tokio::join!(
        async { tokio::try_join!(src.user_boot(), src.counts()) },
        super::sections::fetch_sections(&**src),
    );
    let (boot, counts) = boot_counts?;
    let (mut convs, unexplained) = merge(&boot, &counts, &auth.user_id);
    if convs.is_empty() && unexplained {
        return Err(SyncError::Unreadable);
    }
    // The cache's copy; the model's is checked again under the lock that applies it.
    keep_last_read(&mut convs, &ctx.model.lock().unwrap(), since);
    let icon = boot.team.icon.clone().map(drop_token);
    let me = user_record(boot.self_user.clone());
    let written = (|| {
        let store = ctx.store.lock().unwrap();
        let team_url = match accepted {
            Some(_) => auth.url.to_string(),
            None => store.workspace()?.map(|w| w.team_url).unwrap_or_default(),
        };
        store.put_workspace(&WorkspaceRecord {
            team_id: auth.team_id.clone(),
            team_name: auth.team.clone(),
            team_url: team_url.clone(),
            self_user_id: auth.user_id.clone(),
            icon_url: icon.clone(),
        })?;
        store.replace_conversations(&convs)?;
        Ok::<_, SyncError>(team_url)
    })();
    let team_url = match written {
        Ok(url) => url,
        Err(e) => {
            // Slack's newer read cursor stands without the cache: raises apply, nothing else.
            ctx.model.lock().unwrap().apply_raises(&convs);
            return Err(e);
        }
    };
    let peers = peers(&convs).into_iter().collect();
    let muted = {
        let mut m = ctx.model.lock().unwrap();
        m.workspace_name = auth.team;
        m.workspace_url = team_url;
        m.self_id = Some(auth.user_id);
        m.team_id = Some(auth.team_id);
        m.workspace_icon = icon;
        keep_last_read(&mut convs, &m, since);
        m.apply_raises(&convs);
        m.convs = convs;
        m.views.set_thread_counts(counts.threads);
        // A close since this sync began is newer than boot's open list.
        if m.hidden_gen == hidden_gen {
            for id in open_dms(&boot) {
                m.hidden.remove(id);
            }
        }
        // A mute pref_change since this sync began is newer than boot's lists.
        (m.mute_gen == mute_gen).then(|| {
            m.muted = boot
                .muted
                .iter()
                .map(|(pref, ids)| (pref.clone(), ids.iter().cloned().collect()))
                .collect();
            m.muted_ids()
        })
    };
    if let Some(ids) = muted {
        ctx.store.lock().unwrap().replace_muted(&ids)?;
    }
    super::sections::apply(ctx, sections, boot.channel_sort.as_deref(), sort_gen)?;
    presence::subscribe(ctx);
    ctx.add_users(vec![me])?;
    let missing = ctx.known_users(peers)?;
    // The sidebar shows now with the peers the cache knows; the rest fill in once fetched.
    ctx.publish();
    let fetched = fetch_users(src, missing).await?;
    ctx.add_users(fetched)?;
    // Shown once: "Try again" or the next success clears it.
    ctx.model.lock().unwrap().status = if ctx.in_memory.swap(false, Ordering::SeqCst) {
        Status::Error(MEMORY_CACHE.into())
    } else {
        Status::Ready
    };
    Ok(())
}

/// Fetches `emoji.list` once per launch into the cache and the model. The flag stays set
/// only after a success: a failure keeps what the cache had and tries again at the next sync.
async fn refresh_emoji<S: SlackSource + 'static>(ctx: Arc<Ctx<S>>) {
    if ctx.emoji_fetched.swap(true, Ordering::SeqCst) {
        return;
    }
    let Ok(list) = ctx.source.emoji_list().await else {
        ctx.emoji_fetched.store(false, Ordering::SeqCst);
        return;
    };
    let pairs: Vec<(String, String)> = list
        .emoji
        .into_iter()
        .map(|(name, v)| match v {
            slack_api::EmojiValue::Url(url) => (name, drop_token(url)),
            slack_api::EmojiValue::Alias(target) => (name, format!("alias:{target}")),
        })
        .collect();
    // A cache that cannot be written still gives this launch its emoji.
    let _ = ctx.store.lock().unwrap().replace_custom_emoji(&pairs);
    ctx.model
        .lock()
        .unwrap()
        .set_emoji(CustomEmoji::from_pairs(pairs));
    ctx.publish();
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
