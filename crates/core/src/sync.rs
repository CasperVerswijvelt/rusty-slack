//! Cache-first sync on its own runtime thread, and the published view.

use crate::compose::encode_outgoing;
use crate::custom_emoji::CustomEmoji;
use crate::demo::{self, DemoSource};
use crate::drafts::{self, Drafts, Unsaved, composer_key};
use crate::jump::{JumpItem, JumpKind};
use crate::media::{self, DownloadState, MediaCache, MediaKey, MediaOptions, MediaState};
use crate::model::{CACHED_MUTE, Model, ReadState, Thread, insert_sorted};
use crate::notify::Notification;
use crate::realtime;
use crate::search_state::{self, SearchView};
use crate::source::{DemoWorkspace, SessionClient, SlackSource, Source, api_base};
use crate::typing::TypingEntry;
use crate::user_refresh::{self, UserRefresh};
use crate::view::{ChannelKind, MessageRow, SidebarSection, ThreadView, ts_num};
use crate::{presence, typing, window};
use chrono_tz::Tz;
use slack_api::{ConversationCounts, Counts, GatewaySender, OutFrame, Presence, User, UserBoot};
use slack_auth::{SessionStore, StoredSession};
use slack_store::{
    ConversationKind, ConversationRecord, FileRecord, MessageRecord, ReactionRecord, Store,
    ThumbRecord, UserRecord, WorkspaceRecord,
};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use tokio::sync::watch;
use tokio::task::JoinSet;

/// Messages fetched and shown per conversation.
pub(crate) const HISTORY_LIMIT: usize = 100;
/// Replies asked for per `conversations.replies` page.
const THREAD_PAGE: u32 = 200;
/// Most replies a thread loads (D31).
const THREAD_CAP: usize = 1000;
/// Most `users.info` requests in flight at once.
const USER_FETCHES: usize = 4;
/// How long the newest message must stay in view before it counts as read (D9).
const VIEWED_DELAY: std::time::Duration = std::time::Duration::from_secs(1);
/// The longest [`Core::flush_drafts`] waits for the sync thread.
const FLUSH_WAIT: std::time::Duration = std::time::Duration::from_secs(1);
/// Shown when the platform secret store would not give the saved session (denied or failed).
#[cfg(target_os = "macos")]
const KEYCHAIN_UNREADABLE: &str = "Could not read your saved Slack session from the Keychain.";
#[cfg(target_os = "windows")]
const KEYCHAIN_UNREADABLE: &str =
    "Could not read your saved Slack session from the credential store.";
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
const KEYCHAIN_UNREADABLE: &str = "Could not read your saved Slack session from the secret store.";
/// Shown once, after the first sync, when the cache file could not be opened.
const MEMORY_CACHE: &str = "Cache unavailable: drafts will not be kept.";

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
    /// Sends `text` as typed (escaped here); blank text is ignored. With `thread_ts`, a reply
    /// in that thread, `broadcast` also posting it to the conversation.
    Send {
        channel: String,
        thread_ts: Option<String>,
        text: String,
        broadcast: bool,
    },
    /// Replaces the text of message `ts` with `text` as typed.
    Edit {
        channel: String,
        ts: String,
        text: String,
    },
    Delete {
        channel: String,
        ts: String,
    },
    /// Adds the signed-in user's reaction `name` to message `ts`, or removes it.
    ToggleReaction {
        channel: String,
        ts: String,
        name: String,
    },
    /// Marks the conversation read up to its newest message, at once (Esc).
    MarkRead {
        channel: String,
    },
    /// The open conversation shows its newest message: marked read after a second (D9).
    ViewedLatest {
        channel: String,
    },
    /// The open conversation's list left its newest message: not at the latest (D8, D9)
    /// until the next [`Command::ViewedLatest`].
    ScrolledAway {
        channel: String,
    },
    /// Sends a failed message again.
    RetrySend {
        local_id: u64,
    },
    /// Drops a failed message.
    DiscardFailed {
        local_id: u64,
    },
    /// Loads an image; [`Core::media`] has it once [`Core::media_generation`] moves.
    LoadMedia(MediaKey),
    /// Saves file `file_id` of loaded message `ts` to the downloads folder;
    /// [`ViewState::downloads`] tracks it. Sent again after `Done`, it saves another copy
    /// (`name (1)`): the app disables the button once done.
    Download {
        channel: String,
        ts: String,
        file_id: String,
    },
    /// The text of composer `key` ([`composer_key`]) changed: saved as its draft 400 ms
    /// after the last change; blank text deletes it.
    SaveDraft {
        key: String,
        text: String,
    },
    /// The window gained or lost focus: a notification for the open conversation waits for
    /// the loss.
    WindowFocus(bool),
    /// The composer of `channel` (thread `thread_ts`) was edited: a `typing` frame, at most
    /// one per 3 s per conversation or thread, only while connected. Snap runs are demo only,
    /// so their frames go to the demo's recording sender, never to Slack.
    Typing {
        channel: String,
        thread_ts: Option<String>,
    },
    /// Signs out of this workspace locally; Slack is never called. Stops the live connection,
    /// closes the cache, and for a core from [`Core::launch_team`] or [`Core::launch`] deletes
    /// `cache-<team>.sqlite` (with `-wal` and `-shm`) and the saved session. The demo and
    /// [`Core::start`] change memory only. Ends in `Status::SignedOut { by_user: true }`; the
    /// core then handles no more commands.
    SignOut,
    /// Searches messages for `query` as typed (modifiers such as `from:@name` included).
    /// Page 1 replaces the open search; a later page appends to it, and only follows the last
    /// loaded page of the same query while [`crate::SearchView::has_more`]. A blank query
    /// does nothing.
    Search {
        query: String,
        page: u32,
    },
    /// Closes the search; an answer still on its way is dropped.
    CloseSearch,
    /// Opens `channel` (also one the sidebar lacks) on 25 messages at or before `ts` and 25
    /// after it, and sets [`ViewState::highlight`]. A reply (`thread_ts` set and not `ts`)
    /// centres on its parent and opens the thread, the reply in
    /// [`ViewState::thread_highlight`]. The window is not cached; while
    /// [`ViewState::has_newer`], live messages wait and `ViewedLatest` marks nothing.
    JumpToMessage {
        channel: String,
        ts: String,
        thread_ts: Option<String>,
    },
    /// The list of the open `channel` reached its end while [`ViewState::has_newer`]: loads
    /// the next newer page, one at a time.
    LoadNewer {
        channel: String,
    },
    /// The tint of `pane` ended its fade: clears that pane's highlight
    /// ([`ViewState::highlight`] or [`ViewState::thread_highlight`]), the other stays.
    HighlightSeen {
        pane: window::HighlightPane,
    },
    /// Sent by [`Core::flush_drafts`]: writes pending drafts, then acknowledges the ticket.
    /// Only the core can make a ticket.
    #[doc(hidden)]
    FlushDrafts(FlushTicket),
    /// Demo only: emits the next simulated event at once, live or not (tests and scene snaps).
    /// Other sources ignore it.
    #[cfg(feature = "test-support")]
    DemoTick,
}

/// A [`Command::FlushDrafts`] ticket. Its field is private: only [`Core::flush_drafts`] makes one.
#[doc(hidden)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FlushTicket(u64);

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Status {
    /// Showing cached data (possibly none) while the first sync runs.
    #[default]
    Loading,
    Ready,
    /// Slack is unreachable; showing cached data.
    Offline,
    /// Signed out: by the user ([`Command::SignOut`]), or Slack ended the session.
    SignedOut {
        by_user: bool,
    },
    /// No stored session: sign in. A failed Keychain read is an [`Status::Error`] instead.
    NoSession,
    /// A short plain message for the user: no URL, token or cookie.
    Error(String),
}

impl Status {
    /// Slack ended the session (the user did not sign out).
    pub fn session_ended(&self) -> bool {
        *self == Status::SignedOut { by_user: false }
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ViewState {
    pub status: Status,
    /// The team this core runs for: the one it was launched for, else the cached one. Empty
    /// while unknown.
    pub team_id: String,
    pub workspace_name: String,
    /// The workspace address without scheme and slash (`acme.slack.com`); empty while unknown.
    pub workspace_url: String,
    /// The team icon, for the rail; `None` draws the initial.
    pub workspace_icon: Option<MediaKey>,
    pub sections: Vec<SidebarSection>,
    pub selected: Option<String>,
    /// `#name` for channels, the peer names for DMs, empty when nothing is selected.
    pub channel_title: String,
    /// Rows of the open conversation, oldest first. Unchanged rows are shared with earlier
    /// views, so a publish costs what changed.
    pub messages: Vec<Arc<MessageRow>>,
    /// Older messages exist before the first of `messages` (D32).
    pub has_older: bool,
    /// The newest sent message of the signed-in user among `messages`.
    pub last_own_ts: Option<String>,
    /// "Message #name" or "Message <name>"; empty when nothing is selected.
    pub composer_placeholder: String,
    /// The open thread pane.
    pub thread: Option<ThreadView>,
    /// Show "Connecting to Slack": the live connection has been down for 3 s (D21).
    pub connecting_banner: bool,
    /// Downloads by file id.
    pub downloads: HashMap<String, DownloadState>,
    /// A downloads folder is set: without one every download would fail.
    pub can_download: bool,
    /// The team's custom emoji, for the picker.
    pub custom_emoji: Arc<CustomEmoji>,
    /// Composer drafts by [`composer_key`], as last edited. Shared until a draft changes.
    pub drafts: Arc<HashMap<String, String>>,
    /// Conversations by when they were last opened, most recent first.
    pub recents: Vec<String>,
    /// Your presence; `None` until Slack says.
    pub self_presence: Option<Presence>,
    /// Your avatar, for the rail.
    pub self_avatar: Option<MediaKey>,
    /// The open direct message's person is active or away (the header dot).
    pub selected_presence: Option<Presence>,
    /// Who is typing, in every conversation; [`ViewState::typing_line`] words it.
    pub typing: Vec<TypingEntry>,
    /// The open search; `None` when closed.
    pub search: Option<SearchView>,
    /// The open conversation shows a jumped window with newer messages on Slack:
    /// [`Command::LoadNewer`] at the end of the list.
    pub has_newer: bool,
    /// The message to scroll to and flash: (channel, ts), until [`Command::HighlightSeen`].
    pub highlight: Option<(String, String)>,
    /// The reply to flash in the open thread.
    pub thread_highlight: Option<String>,
    /// Counts jumps: a new value means a new flash, also for the same message.
    pub highlight_seq: u64,
}

/// What a workspace's rail tile shows besides its icon.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RailBadge {
    /// A conversation that is not muted has unread messages: the white dot.
    pub unread: bool,
    /// Mentions over every conversation, muted ones included: the red count, which wins.
    pub mentions: u32,
}

impl ViewState {
    pub fn rail_badge(&self) -> RailBadge {
        let rows = self.sections.iter().flat_map(|s| &s.rows);
        RailBadge {
            // A muted row is never drawn unread.
            unread: rows.clone().any(|r| r.unread),
            mentions: rows.map(|r| r.mentions).sum(),
        }
    }

    /// What "Jump to..." searches: every conversation of the sidebar (channels, and the people
    /// and groups with a direct message), in sidebar order.
    pub fn jump_items(&self) -> Vec<JumpItem> {
        self.sections
            .iter()
            .flat_map(|s| &s.rows)
            .map(|r| JumpItem {
                id: r.id.clone(),
                label: r.name.clone(),
                kind: match r.kind {
                    ChannelKind::Channel => JumpKind::Channel,
                    ChannelKind::PrivateChannel => JumpKind::PrivateChannel,
                    ChannelKind::Im => JumpKind::Dm,
                    ChannelKind::Mpim => JumpKind::GroupDm,
                },
                avatar: r.avatar.clone(),
                tile: r.tile_label(),
                unread: r.unread,
                presence: r.presence,
            })
            .collect()
    }
}

struct Shared {
    view: Mutex<Arc<ViewState>>,
    on_change: Box<dyn Fn() + Send + Sync>,
    media: MediaCache,
    /// The last [`Command::FlushDrafts`] ticket issued, and the last one done.
    flush_ticket: AtomicU64,
    flushed: (Mutex<u64>, Condvar),
    /// Notifications waiting for [`Core::take_notifications`].
    notifications: Mutex<Vec<Notification>>,
    /// Drafts sent and not on disk yet, for [`Core::flush_drafts`].
    unsaved: Unsaved,
    /// [`Command::SignOut`] ran: every later publish keeps that status, and no draft is
    /// written to the team's cache any more. Set while holding [`Unsaved::lock_disk`].
    signed_out: AtomicBool,
}

impl Shared {
    /// Marks the team signed out once no draft or media write is running; none starts after.
    fn sign_out(&self) {
        let _disk = self.unsaved.lock_disk();
        self.signed_out.store(true, Ordering::SeqCst);
        self.media.close();
    }

    /// Writes the unsaved drafts through a connection of its own (the core thread did not
    /// answer a flush).
    fn write_unsaved(&self) {
        let disk = self.unsaved.lock_disk();
        if !self.signed_out.load(Ordering::SeqCst) {
            self.unsaved.write_direct(&disk);
        }
    }

    fn flushed(&self, ticket: u64) {
        let mut done = self.flushed.0.lock().unwrap();
        *done = (*done).max(ticket);
        self.flushed.1.notify_all();
    }

    fn publish(&self, mut v: ViewState) {
        v.can_download = self.media.downloads_dir.is_some();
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
    /// (in memory if that file cannot be opened) and caches media in
    /// `<data_dir>/media/<team_id>`; demo
    /// builds its data here, so the first [`Core::view`] is complete, and keeps media in
    /// memory. Downloads go to `downloads`; with none they fail. `on_change` runs on the sync
    /// thread after each publish and media arrival: it should only wake the UI, which then
    /// calls [`Core::view`].
    pub fn start(
        data_dir: PathBuf,
        source: Source,
        tz: Tz,
        downloads: Option<PathBuf>,
        on_change: impl Fn() + Send + Sync + 'static,
    ) -> Core {
        match source {
            Source::Demo { live, workspace } => {
                let media = MediaOptions {
                    downloads_dir: downloads,
                    ..MediaOptions::default()
                };
                let (core, ctx, rx) = Self::demo(live, workspace, tz, media, on_change);
                std::thread::Builder::new()
                    .name("slack-core".into())
                    .spawn(move || run(ctx, rx))
                    .expect("spawn sync thread");
                core
            }
            Source::Session(s) => {
                let (store, in_memory) = open_store(&data_dir, &s.team_id);
                let team = s.team_id.clone();
                let media = media_options(&data_dir, Some(&team), downloads);
                let client = session_client(&store, s);
                Self::start_thread(store, client, tz, media, on_change, in_memory, Some(team))
            }
        }
    }

    /// The signed-in app's entry. Returns at once with status `Loading`; everything that can
    /// block runs on the sync thread. There the cache of the first team in `sessions` (known
    /// without the Keychain) is published first, then the session is read (which may wait on a
    /// Keychain prompt) and sync starts on the first team that has one; its cache replaces the
    /// preview when that is another team. No session publishes [`Status::NoSession`]; a failed
    /// read publishes an error and reads again on [`Command::Refresh`]; [`Command::SignOut`]
    /// there forgets the previewed team. Media stays in memory (the team is not known yet);
    /// downloads as in [`Core::start`].
    pub fn launch(
        data_dir: PathBuf,
        sessions: impl SessionStore + Send + 'static,
        tz: Tz,
        downloads: Option<PathBuf>,
        on_change: impl Fn() + Send + Sync + 'static,
    ) -> Core {
        let media = media_options(&data_dir, None, downloads);
        let (core, mut rx) = Self::new(ViewState::default(), media, on_change);
        let shared = core.shared.clone();
        std::thread::Builder::new()
            .name("slack-core".into())
            .spawn(move || {
                let team = sessions.team_ids().ok().and_then(|t| t.into_iter().next());
                let mut cached = team.map(|t| {
                    let (store, in_memory) = open_store(&data_dir, &t);
                    let mut model = load_cache(&store);
                    if !model.convs.is_empty() {
                        shared.publish(model.view(tz));
                    }
                    (t, (store, in_memory), model)
                });
                // Errors carry no secrets. A failed read is not "no session": signing in again
                // could replace a session that still exists.
                let first = loop {
                    if let Ok(s) = sessions.load_all() {
                        break s.into_iter().next();
                    }
                    let preview = |cached: &mut Option<(String, (Store, bool), Model)>, status| {
                        let mut v = cached.as_mut().map(|c| c.2.view(tz)).unwrap_or_default();
                        v.status = status;
                        v
                    };
                    let unreadable = Status::Error(KEYCHAIN_UNREADABLE.into());
                    shared.publish(preview(&mut cached, unreadable));
                    let store = cached.as_ref().map(|c| &c.1.0);
                    match wait_without_session(&mut rx, &shared, true, store) {
                        Waited::Retry => shared.publish(preview(&mut cached, Status::Loading)),
                        // Forgets the previewed team, the one the index lists first.
                        Waited::SignOut => {
                            let mut model = match cached {
                                Some((t, store, model)) => {
                                    shared.sign_out();
                                    drop(store);
                                    forget_team(data_dir, t, sessions)();
                                    model
                                }
                                None => Model::default(),
                            };
                            model.status = Status::SignedOut { by_user: true };
                            return shared.publish(model.view(tz));
                        }
                        Waited::Gone => return,
                    }
                };
                let Some(s) = first else {
                    let mut model = cached.map(|c| c.2).unwrap_or_default();
                    model.status = Status::NoSession;
                    return shared.publish(model.view(tz));
                };
                let ((store, in_memory), mut model) = match cached {
                    Some((t, store, model)) if t == s.team_id => (store, model),
                    previewed => {
                        let store = open_store(&data_dir, &s.team_id);
                        let mut model = load_cache(&store.0);
                        // Another team than the preview: show its cache now, not after sync.
                        if previewed.is_some() {
                            shared.publish(model.view(tz));
                        }
                        (store, model)
                    }
                };
                let team = s.team_id.clone();
                model.home_team = Some(team.clone());
                let client = session_client(&store, s);
                let ctx = Ctx::new(store, model, client, shared, tz);
                ctx.in_memory.store(in_memory, Ordering::SeqCst);
                *ctx.forget.lock().unwrap() = Some(forget_team(data_dir, team, sessions));
                run(ctx, rx);
            })
            .expect("spawn sync thread");
        core
    }

    /// One workspace of [`Core::launch_all`]: returns at once with status `Loading` and
    /// `team_id` set. On the sync thread it publishes the team's cache, then reads its saved
    /// session (only this team's Keychain item, which may wait on a prompt) and syncs. No
    /// session publishes [`Status::NoSession`]; a failed read publishes an error and reads
    /// again on [`Command::Refresh`]. [`Command::SignOut`] works in both. Media and
    /// downloads as in [`Core::start`].
    pub fn launch_team(
        data_dir: PathBuf,
        team: String,
        sessions: impl SessionStore + Send + 'static,
        tz: Tz,
        downloads: Option<PathBuf>,
        on_change: impl Fn() + Send + Sync + 'static,
    ) -> Core {
        let media = media_options(&data_dir, Some(&team), downloads);
        let first = ViewState {
            team_id: team.clone(),
            ..ViewState::default()
        };
        let (core, mut rx) = Self::new(first, media, on_change);
        // Known before the thread opens it: a quit during a Keychain prompt writes there.
        core.shared
            .unsaved
            .set_path(Some(cache_path(&data_dir, &team)));
        let shared = core.shared.clone();
        std::thread::Builder::new()
            .name("slack-core".into())
            .spawn(move || {
                let (store, in_memory) = open_store(&data_dir, &team);
                let mut model = load_cache(&store);
                model.home_team = Some(team.clone());
                if !model.convs.is_empty() {
                    shared.publish(model.view(tz));
                }
                // Errors carry no secrets. A failed read is not "no session": signing in again
                // could replace a session that still exists.
                let session = loop {
                    let unreadable = match sessions.load(&team) {
                        Ok(Some(s)) => break s,
                        Ok(None) => false,
                        Err(_) => true,
                    };
                    model.status = if unreadable {
                        Status::Error(KEYCHAIN_UNREADABLE.into())
                    } else {
                        Status::NoSession
                    };
                    shared.publish(model.view(tz));
                    match wait_without_session(&mut rx, &shared, unreadable, Some(&store)) {
                        Waited::Retry => {
                            model.status = Status::Loading;
                            shared.publish(model.view(tz));
                        }
                        Waited::SignOut => {
                            shared.sign_out();
                            drop(store);
                            forget_team(data_dir, team, sessions)();
                            model.status = Status::SignedOut { by_user: true };
                            return shared.publish(model.view(tz));
                        }
                        Waited::Gone => return,
                    }
                };
                let client = session_client(&store, session);
                let ctx = Ctx::new(store, model, client, shared, tz);
                ctx.in_memory.store(in_memory, Ordering::SeqCst);
                *ctx.forget.lock().unwrap() = Some(forget_team(data_dir, team, sessions));
                run(ctx, rx);
            })
            .expect("spawn sync thread");
        core
    }

    /// One [`Core::launch_team`] per team in `sessions.json`, in its order. Reads only the
    /// index here, never a secret. An unreadable index gives none. First deletes the media
    /// earlier builds kept flat in `<data_dir>/media`.
    pub fn launch_all(
        data_dir: PathBuf,
        sessions: impl SessionStore + Clone + Send + 'static,
        tz: Tz,
        downloads: Option<PathBuf>,
        on_change: impl Fn() + Clone + Send + Sync + 'static,
    ) -> Vec<Core> {
        remove_flat_media(&data_dir);
        let teams = sessions.team_ids().unwrap_or_default();
        teams
            .into_iter()
            .map(|team| {
                Self::launch_team(
                    data_dir.clone(),
                    team,
                    sessions.clone(),
                    tz,
                    downloads.clone(),
                    on_change.clone(),
                )
            })
            .collect()
    }

    /// Syncs `source` into `store`, media and downloads per `media`. The first [`Core::view`]
    /// shows the cache with status `Loading`; `on_change` is not called for it.
    pub fn start_with<S: SlackSource + 'static>(
        store: Store,
        source: S,
        tz: Tz,
        media: MediaOptions,
        on_change: impl Fn() + Send + Sync + 'static,
    ) -> Core {
        Self::start_thread(store, source, tz, media, on_change, false, None)
    }

    /// [`Core::start_with`]; `in_memory`: the cache file could not be opened. `team`: the team
    /// it runs for, when known before the cache.
    fn start_thread<S: SlackSource + 'static>(
        store: Store,
        source: S,
        tz: Tz,
        media: MediaOptions,
        on_change: impl Fn() + Send + Sync + 'static,
        in_memory: bool,
        team: Option<String>,
    ) -> Core {
        let mut model = load_cache(&store);
        model.home_team = team;
        let (core, rx) = Self::new(model.view(tz), media, on_change);
        let ctx = Ctx::new(store, model, source, core.shared.clone(), tz);
        ctx.in_memory.store(in_memory, Ordering::SeqCst);
        std::thread::Builder::new()
            .name("slack-core".into())
            .spawn(move || run(ctx, rx))
            .expect("spawn sync thread");
        core
    }

    /// [`Source::Demo`] on the current tokio runtime instead of a thread of its own, so a test
    /// can drive the 5 s events with paused time. Panics outside a runtime.
    #[cfg(feature = "test-support")]
    pub fn start_demo_in_runtime(
        live: bool,
        workspace: DemoWorkspace,
        tz: Tz,
        on_change: impl Fn() + Send + Sync + 'static,
    ) -> Core {
        let (core, ctx, rx) = Self::demo(live, workspace, tz, MediaOptions::default(), on_change);
        tokio::spawn(serve(ctx, rx));
        core
    }

    /// [`Core::start_with`] on the current tokio runtime instead of a thread of its own, so a
    /// test can drive its timers with paused time. Panics outside a runtime.
    #[cfg(feature = "test-support")]
    pub fn start_in_runtime<S: SlackSource + 'static>(
        store: Store,
        source: S,
        tz: Tz,
        media: MediaOptions,
        on_change: impl Fn() + Send + Sync + 'static,
    ) -> Core {
        let mut model = load_cache(&store);
        let (core, rx) = Self::new(model.view(tz), media, on_change);
        let ctx = Ctx::new(store, model, source, core.shared.clone(), tz);
        tokio::spawn(serve(ctx, rx));
        core
    }

    /// Every demo workspace, main first, each a [`Source::Demo`] core of its own. Downloads
    /// and `on_change` as in [`Core::start`].
    pub fn demo_workspaces(
        live: bool,
        tz: Tz,
        downloads: Option<PathBuf>,
        on_change: impl Fn() + Send + Sync + Clone + 'static,
    ) -> Vec<Core> {
        [DemoWorkspace::Main, DemoWorkspace::Second]
            .into_iter()
            .map(|workspace| {
                let source = Source::Demo { live, workspace };
                Core::start(
                    PathBuf::new(),
                    source,
                    tz,
                    downloads.clone(),
                    on_change.clone(),
                )
            })
            .collect()
    }

    /// The demo: an in-memory [`DemoSource`] run by the normal loop (D27). The cache starts
    /// warm with the same data and the profile's open conversation in full, so the first view
    /// is complete.
    fn demo(
        live: bool,
        workspace: DemoWorkspace,
        tz: Tz,
        media: MediaOptions,
        on_change: impl Fn() + Send + Sync + 'static,
    ) -> (Core, Arc<Ctx<DemoSource>>, UnboundedReceiver<Command>) {
        let data = demo::build_for(workspace);
        let profile = data.profile;
        let store = Store::open_in_memory().expect("in-memory SQLite");
        demo::fill(&store, &data).expect("demo cache");
        // In memory like the rest: the demo writes no file.
        if let Some((key, text)) = profile.draft {
            store.save_draft(key, text, 0).expect("demo cache");
        }
        let source = DemoSource::new(&data, live, tz);
        let mut model = load_cache(&store);
        model.status = Status::Ready;
        let msgs = store
            .latest_messages(profile.open, usize::MAX)
            .expect("demo cache");
        for u in store
            .users(&authors(&msgs).into_iter().collect::<Vec<_>>())
            .unwrap_or_default()
        {
            model.users.insert(u.id.clone(), u);
        }
        model.open(profile.open.into(), msgs, false);
        // The whole history is shown.
        model.older.on_server = false;
        let (core, rx) = Self::new(model.view(tz), media, on_change);
        let ctx = Ctx::new(store, model, source, core.shared.clone(), tz);
        (core, ctx, rx)
    }

    fn new(
        mut first: ViewState,
        media: MediaOptions,
        on_change: impl Fn() + Send + Sync + 'static,
    ) -> (Core, UnboundedReceiver<Command>) {
        first.can_download = media.downloads_dir.is_some();
        let (tx, rx) = unbounded_channel();
        let shared = Arc::new(Shared {
            view: Mutex::new(Arc::new(first)),
            on_change: Box::new(on_change),
            media: MediaCache::new(media),
            flush_ticket: AtomicU64::new(0),
            flushed: (Mutex::new(0), Condvar::new()),
            notifications: Mutex::default(),
            unsaved: Unsaved::default(),
            signed_out: AtomicBool::new(false),
        });
        (Core { shared, tx }, rx)
    }

    /// The latest published state. Cheap: clones an `Arc`.
    pub fn view(&self) -> Arc<ViewState> {
        self.shared.view.lock().unwrap().clone()
    }

    /// The state of an image asked for with [`Command::LoadMedia`]; `None` when not asked
    /// for, or dropped from memory since (ask again).
    pub fn media(&self, key: &MediaKey) -> Option<MediaState> {
        self.shared.media.get(key)
    }

    /// Bumped each time an image finishes loading or fails.
    pub fn media_generation(&self) -> u64 {
        self.shared.media.generation()
    }

    /// The notifications raised since the last call, oldest first. Call it on every wake.
    pub fn take_notifications(&self) -> Vec<Notification> {
        std::mem::take(&mut *self.shared.notifications.lock().unwrap())
    }

    pub fn send(&self, cmd: Command) {
        if let Command::SaveDraft { key, text } = &cmd {
            self.shared.unsaved.edited(key, text);
        }
        // Fails only once the sync thread is gone; nothing is left to do then.
        let _ = self.tx.send(cmd);
    }

    /// Writes the drafts still waiting out their delay, after every command sent before it.
    /// Blocks until done (for quit): a second for the core thread, then, when it has not
    /// answered (busy or gone), the drafts it has not written go to the cache file directly.
    /// Must not run on the core's own runtime.
    pub fn flush_drafts(&self) {
        let ticket = self.shared.flush_ticket.fetch_add(1, Ordering::SeqCst) + 1;
        let answered = self
            .tx
            .send(Command::FlushDrafts(FlushTicket(ticket)))
            .is_ok()
            && {
                let (done, cv) = &self.shared.flushed;
                let guard = done.lock().unwrap();
                let (done, _) = cv
                    .wait_timeout_while(guard, FLUSH_WAIT, |d| *d < ticket)
                    .unwrap();
                *done >= ticket
            };
        if !answered {
            self.shared.write_unsaved();
        }
    }
}

/// What a core without a session got while it waited.
enum Waited {
    /// "Try again": read the session again.
    Retry,
    SignOut,
    /// The [`Core`] was dropped.
    Gone,
}

/// Waits for a command a core without a session can act on: [`Command::SignOut`], and
/// [`Command::Refresh`] when `retry`. Drafts go into `store` (the team's cache) at once, so a
/// flush has nothing left to wait for.
fn wait_without_session(
    rx: &mut UnboundedReceiver<Command>,
    shared: &Shared,
    retry: bool,
    store: Option<&Store>,
) -> Waited {
    let write = || {
        if let Some(store) = store {
            let _disk = shared.unsaved.lock_disk();
            shared.unsaved.write_into(store);
        }
    };
    loop {
        match rx.blocking_recv() {
            Some(Command::Refresh) if retry => return Waited::Retry,
            Some(Command::SignOut) => return Waited::SignOut,
            Some(Command::SaveDraft { key, .. }) => {
                shared.unsaved.handled(&key);
                write();
            }
            Some(Command::FlushDrafts(FlushTicket(t))) => {
                write();
                shared.flushed(t);
            }
            Some(_) => {}
            None => return Waited::Gone,
        }
    }
}

/// What [`Command::SignOut`] removes from disk once the cache is closed.
type Forget = Box<dyn FnOnce() + Send>;

/// Deletes `team`'s cache files and media folder, then its saved session (platform store
/// item and `sessions.json` entry). File errors are ignored; a session that could not be
/// deleted comes back at the next launch.
fn forget_team(
    data_dir: PathBuf,
    team: String,
    sessions: impl SessionStore + Send + 'static,
) -> Forget {
    Box::new(move || {
        let path = cache_path(&data_dir, &team);
        for suffix in ["", "-wal", "-shm"] {
            let mut p = path.clone().into_os_string();
            p.push(suffix);
            let _ = std::fs::remove_file(p);
        }
        if let Some(media) = team_media_dir(&data_dir, &team) {
            let _ = std::fs::remove_dir_all(media);
        }
        let _ = sessions.delete(&team);
    })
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

/// Media cached in [`team_media_dir`]; memory only without a data dir (demo) or a team.
fn media_options(data_dir: &Path, team: Option<&str>, downloads: Option<PathBuf>) -> MediaOptions {
    MediaOptions {
        cache_dir: team.and_then(|t| team_media_dir(data_dir, t)),
        downloads_dir: downloads,
        ..MediaOptions::default()
    }
}

/// `<data_dir>/cache-<team>.sqlite`, the team id kept to letters and digits.
fn cache_path(data_dir: &Path, team_id: &str) -> PathBuf {
    data_dir.join(format!("cache-{}.sqlite", file_team(team_id)))
}

/// `<data_dir>/media/<team>`, the team's disk media, the team id kept to letters and digits.
/// `None` without a data dir or a team id left (never the shared `media` folder itself).
pub fn team_media_dir(data_dir: &Path, team_id: &str) -> Option<PathBuf> {
    let team = file_team(team_id);
    (!data_dir.as_os_str().is_empty() && !team.is_empty())
        .then(|| data_dir.join("media").join(team))
}

/// Deletes the files directly in `<data_dir>/media` (every team's media, kept there by earlier
/// builds); the team folders stay. Errors are ignored: the cache is disposable.
fn remove_flat_media(data_dir: &Path) {
    if data_dir.as_os_str().is_empty() {
        return;
    }
    let Ok(entries) = std::fs::read_dir(data_dir.join("media")) else {
        return;
    };
    for e in entries.flatten() {
        if e.file_type().is_ok_and(|t| t.is_file()) {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

/// The team id as used in file names: letters and digits only.
fn file_team(team_id: &str) -> String {
    team_id
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .collect()
}

/// The team's cache file, or an in-memory cache (`true`) when it cannot be opened.
fn open_store(data_dir: &Path, team_id: &str) -> (Store, bool) {
    // A missing directory makes `Store::open` fail, which falls back below.
    let _ = std::fs::create_dir_all(data_dir);
    match Store::open(&cache_path(data_dir, team_id)) {
        Ok(store) => (store, false),
        Err(_) => (Store::open_in_memory().expect("in-memory SQLite"), true),
    }
}

/// The cached sidebar. An unreadable cache starts empty; sync refills it.
fn load_cache(store: &Store) -> Model {
    let mut m = Model::default();
    if let Ok(Some(ws)) = store.workspace() {
        m.workspace_name = ws.team_name;
        m.workspace_url = ws.team_url;
        m.self_id = Some(ws.self_user_id).filter(|id| !id.is_empty());
        m.team_id = Some(ws.team_id).filter(|id| !id.is_empty());
        m.workspace_icon = ws.icon_url;
    }
    m.convs = store.conversations().unwrap_or_default();
    m.set_emoji(CustomEmoji::from_pairs(
        store.custom_emoji().unwrap_or_default(),
    ));
    let peers = peers(&m.convs);
    for u in store.users(&peers).unwrap_or_default() {
        m.users.insert(u.id.clone(), u);
    }
    m.drafts = Arc::new(store.drafts().unwrap_or_default().into_iter().collect());
    m.recents = store.recents().unwrap_or_default();
    let cached = store.muted().unwrap_or_default().into_iter().collect();
    m.muted = BTreeMap::from([(CACHED_MUTE.to_owned(), cached)]);
    m
}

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

pub(crate) struct Ctx<S> {
    pub source: Arc<S>,
    pub store: Mutex<Store>,
    pub model: Mutex<Model>,
    /// Lock order: `drafts`, then [`Unsaved::lock_disk`], then `store` or `model`.
    pub drafts: Mutex<Drafts>,
    shared: Arc<Shared>,
    tz: Tz,
    syncing: AtomicBool,
    /// A sync was asked for while one ran: another follows it ([`sync_fresh`]).
    sync_again: AtomicBool,
    /// The last full sync succeeded.
    sync_ok: AtomicBool,
    /// The realtime stream was asked for (once per core).
    realtime_started: AtomicBool,
    /// `emoji.list` was fetched this launch.
    emoji_fetched: AtomicBool,
    /// Set on sign-out: the realtime stream stops.
    pub stop: watch::Sender<bool>,
    /// The cache is in memory (its file could not be opened) and that was not shown yet.
    in_memory: AtomicBool,
    /// Run by [`Command::SignOut`]: deletes the team's files and saved session.
    forget: Mutex<Option<Forget>>,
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

    fn new(store: Store, model: Model, source: S, shared: Arc<Shared>, tz: Tz) -> Arc<Self> {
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
    fn has_conversation(&self, id: &str) -> bool {
        let m = self.model.lock().unwrap();
        m.convs.iter().any(|c| c.id == id) || m.window.visiting.as_ref().is_some_and(|v| v.id == id)
    }

    /// Stores a message Slack confirmed a change of, then publishes.
    fn store_message(&self, rec: Option<MessageRecord>) {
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

fn run<S: SlackSource + 'static>(ctx: Arc<Ctx<S>>, rx: UnboundedReceiver<Command>) {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("tokio runtime");
    rt.block_on(serve(ctx, rx));
}

/// Syncs, then handles commands in order until the [`Core`] is dropped. Model changes a
/// command makes at once happen here; Slack calls run in their own tasks.
async fn serve<S: SlackSource + 'static>(ctx: Arc<Ctx<S>>, mut rx: UnboundedReceiver<Command>) {
    // The cache knows the team: connect now, so an offline start keeps retrying.
    start_realtime(&ctx);
    if ctx.source.demo_live() {
        tokio::spawn(demo::ticker(ctx.clone()));
    }
    tokio::spawn(user_refresh::run(ctx.clone()));
    tokio::spawn(sync(ctx.clone(), false));
    while let Some(cmd) = rx.recv().await {
        match cmd {
            // Only a row of this sidebar: a click on another team's preview never lands here.
            Command::OpenChannel(id) if !ctx.has_conversation(&id) => {}
            Command::OpenChannel(id) => {
                // Opening a conversation leaves the results.
                if ctx.model.lock().unwrap().search.is_some() {
                    search_state::close(&mut ctx.model.lock().unwrap());
                    ctx.publish();
                }
                drafts::opened(&ctx, &id);
                tokio::spawn(open_channel(ctx.clone(), id));
            }
            Command::Refresh => {
                tokio::spawn(sync(ctx.clone(), true));
            }
            // Checked here, in order, so a burst of requests fetches one page.
            Command::LoadOlder => {
                if let Some((id, oldest, detached)) = ctx.begin_older() {
                    tokio::spawn(load_older(ctx.clone(), id, oldest, detached));
                }
            }
            Command::OpenThread { channel, .. } if !ctx.has_conversation(&channel) => {}
            Command::OpenThread { channel, ts } => {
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
            } => {
                let Some(text) = encode_outgoing(&text) else {
                    continue;
                };
                let draft = ctx
                    .drafts
                    .lock()
                    .unwrap()
                    .generation(&composer_key(&channel, thread_ts.as_deref()));
                let id = ctx.model.lock().unwrap().add_local(
                    channel,
                    thread_ts,
                    text,
                    broadcast,
                    now_ts(),
                    draft,
                );
                ctx.publish();
                tokio::spawn(post(ctx.clone(), id));
            }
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
            } => window::jump(&ctx, channel, ts, thread_ts),
            Command::LoadNewer { channel } => window::load_newer(&ctx, channel),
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
                    // Newer messages are not loaded: none of them is seen.
                    if m.jumped(&channel) {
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

/// Now as a Slack ts: the time label of a message being sent.
fn now_ts() -> String {
    let now = chrono::Utc::now();
    format!("{}.{:06}", now.timestamp(), now.timestamp_subsec_micros())
}

/// Posts local message `id`. Sent, it becomes the posted message in the model and the store,
/// and its composer's draft goes unless edited since its Send ([`Drafts::generation`]);
/// failed, it stays as a failed row (signed out on invalid auth).
async fn post<S: SlackSource + 'static>(ctx: Arc<Ctx<S>>, id: u64) {
    let Some((channel, thread_ts, text, broadcast, draft)) = ({
        let mut m = ctx.model.lock().unwrap();
        m.local_mut(id).map(|l| {
            (
                l.rec.channel.clone(),
                l.rec.thread_ts.clone(),
                l.rec.text.clone(),
                l.broadcast,
                l.draft,
            )
        })
    }) else {
        return;
    };
    let r = ctx
        .source
        .post_message(&channel, &text, thread_ts.as_deref(), broadcast)
        .await;
    let msg = match r {
        Ok(msg) => msg,
        Err(e) => {
            let mut m = ctx.model.lock().unwrap();
            // Its echo arrived by text: Slack has it after all. A fallback echo, or one that
            // belongs to another send already posted, may not be this one, so the send fails
            // visibly and that message stays (D29).
            let posted = |ts: &str| m.recent_posts.iter().any(|(c, t)| *c == channel && t == ts);
            let own_echo = m
                .local
                .iter()
                .find(|l| l.id == id)
                .is_some_and(|l| l.echo_by_text && !l.echo.as_deref().is_some_and(posted));
            if own_echo {
                m.local.retain(|l| l.id != id);
            } else if let Some(l) = m.local_mut(id) {
                l.failed = true;
                l.echo = None;
            }
            drop(m);
            return match e {
                slack_api::Error::InvalidAuth => ctx.fail(e.into()),
                _ => ctx.publish(),
            };
        }
    };
    let key = composer_key(&channel, thread_ts.as_deref());
    let Some(mut rec) = records(&channel, vec![msg]).pop() else {
        return;
    };
    if rec.thread_ts.is_none() {
        rec.thread_ts = thread_ts;
    }
    if rec.user.is_none() {
        rec.user = ctx.model.lock().unwrap().self_id.clone();
    }
    let parent = ctx.model.lock().unwrap().posted(id, rec.clone());
    let stored = ctx.store.lock().unwrap().put_messages(
        &channel,
        &[rec].into_iter().chain(parent).collect::<Vec<_>>(),
    );
    // The store guard above is gone: `sent` takes the drafts lock first.
    let stored = stored.and_then(|()| drafts::sent(&ctx, &key, draft));
    match stored {
        Ok(()) => ctx.publish(),
        Err(e) => ctx.fail(e.into()),
    }
}

/// Shows the new text at once; stores it once Slack confirms, puts the old text back if not.
fn edit<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, channel: String, ts: String, text: String) {
    let Some(text) = encode_outgoing(&text) else {
        return;
    };
    let mut before = None;
    ctx.model.lock().unwrap().update(&channel, &ts, |m| {
        before = Some((m.text.clone(), m.edited));
        m.text = text.clone();
        m.edited = true;
    });
    let Some((old_text, old_edited)) = before else {
        return;
    };
    ctx.publish();
    let ctx = ctx.clone();
    tokio::spawn(async move {
        let r = ctx.source.update_message(&channel, &ts, &text).await;
        let mut m = ctx.model.lock().unwrap();
        match r {
            Ok(()) => {
                let rec = m.find(&channel, &ts).cloned();
                drop(m);
                ctx.store_message(rec);
            }
            Err(e) => {
                m.update(&channel, &ts, |r| {
                    if r.text == text {
                        r.text = old_text.clone();
                        r.edited = old_edited;
                    }
                });
                drop(m);
                ctx.fail(e.into());
            }
        }
    });
}

/// Hides the message at once; deletes it from the store once Slack confirms (D33), puts it
/// back if not.
fn delete<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, channel: String, ts: String) {
    let Some((rec, in_channel, in_thread)) = ctx.model.lock().unwrap().remove(&channel, &ts) else {
        return;
    };
    ctx.publish();
    let ctx = ctx.clone();
    tokio::spawn(async move {
        match ctx.source.delete_message(&channel, &ts).await {
            Ok(()) => match ctx.store.lock().unwrap().delete_message(&channel, &ts) {
                Ok(()) => ctx.publish(),
                Err(e) => ctx.fail(e.into()),
            },
            Err(e) => {
                ctx.model
                    .lock()
                    .unwrap()
                    .restore(rec, in_channel, in_thread);
                ctx.fail(e.into());
            }
        }
    });
}

/// Adds or removes the signed-in user's reaction at once; stores it once Slack confirms,
/// undoes it if not.
fn toggle_reaction<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    channel: String,
    ts: String,
    name: String,
) {
    let (me, add) = {
        let mut m = ctx.model.lock().unwrap();
        let Some(me) = m.self_id.clone() else { return };
        let Some(add) = m.find(&channel, &ts).map(|r| {
            !r.reactions
                .iter()
                .any(|r| r.name == name && r.users.contains(&me))
        }) else {
            return;
        };
        m.update(&channel, &ts, |r| toggle(&mut r.reactions, &name, &me, add));
        (me, add)
    };
    ctx.publish();
    let ctx = ctx.clone();
    tokio::spawn(async move {
        let r = if add {
            ctx.source.add_reaction(&channel, &ts, &name).await
        } else {
            ctx.source.remove_reaction(&channel, &ts, &name).await
        };
        let mut m = ctx.model.lock().unwrap();
        match r {
            Ok(()) => {
                let rec = m.find(&channel, &ts).cloned();
                drop(m);
                ctx.store_message(rec);
            }
            Err(e) => {
                // Undoes this toggle only: other reactions changed meanwhile stay.
                m.update(&channel, &ts, |r| {
                    let listed = r
                        .reactions
                        .iter()
                        .any(|x| x.name == name && x.users.contains(&me));
                    if listed == add {
                        toggle(&mut r.reactions, &name, &me, !add);
                    }
                });
                drop(m);
                ctx.fail(e.into());
            }
        }
    });
}

/// Adds (`add`) or removes `me` from reaction `name`; a reaction nobody has left goes away.
pub(crate) fn toggle(reactions: &mut Vec<ReactionRecord>, name: &str, me: &str, add: bool) {
    let at = reactions.iter().position(|r| r.name == name);
    match (at, add) {
        (Some(i), true) => {
            let r = &mut reactions[i];
            if !r.users.iter().any(|u| u == me) {
                r.users.push(me.to_string());
                r.count += 1;
            }
        }
        (None, true) => reactions.push(ReactionRecord {
            name: name.to_string(),
            count: 1,
            users: vec![me.to_string()],
        }),
        (Some(i), false) => {
            let r = &mut reactions[i];
            if let Some(u) = r.users.iter().position(|u| u == me) {
                r.users.remove(u);
                r.count = r.count.saturating_sub(1);
            } else if r.count as usize > r.users.len() {
                // `users` may list fewer than `count`: someone unlisted took theirs back.
                r.count -= 1;
            }
            if r.count == 0 {
                reactions.remove(i);
            }
        }
        (None, false) => {}
    }
}

/// Marks `channel` read at `ts` after [`VIEWED_DELAY`], unless another mark replaced this one
/// or the conversation closed meanwhile.
async fn mark_after_delay<S: SlackSource + 'static>(ctx: Arc<Ctx<S>>, channel: String, ts: String) {
    tokio::time::sleep(VIEWED_DELAY).await;
    {
        let mut m = ctx.model.lock().unwrap();
        let key = (channel.clone(), ts.clone());
        if m.pending_mark.as_ref() != Some(&key) {
            return;
        }
        m.pending_mark = None;
        if m.selected.as_deref() != Some(channel.as_str()) || !m.needs_mark(&channel, &ts) {
            return;
        }
    }
    mark(&ctx, channel, ts);
}

/// Marks `channel` read up to `ts` at once; stores the cursor once Slack confirms, puts the
/// read state back if not.
fn mark<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, channel: String, ts: String) {
    let Some(before): Option<ReadState> = ctx.model.lock().unwrap().mark(&channel, &ts) else {
        return;
    };
    ctx.publish();
    let ctx = ctx.clone();
    tokio::spawn(async move {
        match ctx.source.mark(&channel, &ts).await {
            Ok(()) => {
                let conv = {
                    let m = ctx.model.lock().unwrap();
                    m.convs.iter().find(|c| c.id == channel).cloned()
                };
                let stored = match conv {
                    Some(conv) => ctx.store.lock().unwrap().put_conversations(&[conv]),
                    None => Ok(()),
                };
                match stored {
                    Ok(()) => ctx.publish(),
                    Err(e) => ctx.fail(e.into()),
                }
            }
            Err(e) => {
                ctx.model.lock().unwrap().unmark(&channel, &ts, before);
                ctx.fail(e.into());
            }
        }
    });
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
        let r = sync_inner(&ctx).await;
        ctx.sync_ok.store(r.is_ok(), Ordering::SeqCst);
        ctx.syncing.store(false, Ordering::SeqCst);
        if let Err(e) = r {
            return ctx.fail(e);
        }
        start_realtime(&ctx);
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
    let (mute_gen, hidden_gen) = {
        let m = ctx.model.lock().unwrap();
        (m.mute_gen, m.hidden_gen)
    };
    let (boot, counts) = tokio::try_join!(src.user_boot(), src.counts())?;
    let (mut convs, unexplained) = merge(&boot, &counts, &auth.user_id);
    if convs.is_empty() && unexplained {
        return Err(SyncError::Unreadable);
    }
    keep_last_read(&mut convs, &ctx.model.lock().unwrap().convs);
    let icon = boot.team.icon.clone().map(drop_token);
    let me = user_record(boot.self_user.clone());
    let team_url = {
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
        team_url
    };
    let peers = peers(&convs).into_iter().collect();
    let muted = {
        let mut m = ctx.model.lock().unwrap();
        m.workspace_name = auth.team;
        m.workspace_url = team_url;
        m.self_id = Some(auth.user_id);
        m.team_id = Some(auth.team_id);
        m.workspace_icon = icon;
        m.convs = convs;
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

async fn open_channel<S: SlackSource + 'static>(ctx: Arc<Ctx<S>>, id: String) {
    let cached = (|| -> Result<(), SyncError> {
        // Open again: keep what is loaded and the divider, refetch only. A jumped window
        // goes back to the latest.
        {
            let m = ctx.model.lock().unwrap();
            if m.selected.as_deref() == Some(id.as_str()) && !m.window.active {
                return Ok(());
            }
        }
        open_latest(&ctx, &id, |m, msgs, older| {
            m.open(id.clone(), msgs, older);
            // Another conversation closes the thread pane (D38).
            m.thread = None;
        })
    })();
    match cached {
        Ok(()) => ctx.publish(),
        Err(e) => return ctx.fail(e),
    }
    if fetch_history(&ctx, id).await {
        sync(ctx, false).await;
    }
}

/// Loads the cached latest messages of `id` and their known authors, then hands them to `open`
/// under the model lock. Shared by an open and a jump that ends.
pub(crate) fn open_latest<S>(
    ctx: &Ctx<S>,
    id: &str,
    open: impl FnOnce(&mut Model, Vec<MessageRecord>, bool),
) -> Result<(), SyncError> {
    let (msgs, older) = {
        let store = ctx.store.lock().unwrap();
        let msgs = store.latest_messages(id, HISTORY_LIMIT)?;
        let older = cached_before(&store, id, msgs.first())?;
        (msgs, older)
    };
    ctx.known_users(authors(&msgs))?;
    open(&mut ctx.model.lock().unwrap(), msgs, older);
    Ok(())
}

/// Fetches the latest messages and their unknown authors, drops cached
/// messages Slack no longer has, then publishes. Messages that arrive meanwhile stay (D29).
/// A newer history request of `id` drops the answer (#5). While `id` shows a jumped window
/// with newer messages, only the cache takes the page.
/// Returns true when the fetch worked but the last full sync did not: the caller should sync
/// again.
pub(crate) async fn fetch_history<S: SlackSource + 'static>(ctx: &Ctx<S>, id: String) -> bool {
    let (fetch, req, jumped) = {
        let mut m = ctx.model.lock().unwrap();
        let jumped = m.jumped(&id);
        let req = if jumped {
            m.history_now(&id)
        } else {
            m.bump_history(&id)
        };
        (m.begin_fetch(&id, None), req, jumped)
    };
    let current = |m: &Model| m.history_now(&id) == req;
    let r = async {
        let page = ctx
            .source
            .conversation_history(&id, HISTORY_LIMIT as u32, None)
            .await?;
        let recs = records(&id, page.messages);
        // The page covers everything from its oldest message on, or the
        // whole history when there is no more.
        let oldest = recs.first();
        let arrived = {
            let m = ctx.model.lock().unwrap();
            if !current(&m) {
                return Ok(false);
            }
            m.arrivals(fetch, &recs)
        };
        let cached_older = {
            let store = ctx.store.lock().unwrap();
            if !page.has_more || oldest.is_some() {
                let from = oldest.map(|m| m.ts.as_str()).filter(|_| page.has_more);
                let all: Vec<_> = recs.iter().chain(&arrived).cloned().collect();
                store.replace_messages(&id, &all, from)?;
            }
            cached_before(&store, &id, oldest)?
        };
        let missing = ctx.known_users(authors(&recs))?;
        let fetched = fetch_users(&ctx.source, missing).await?;
        ctx.add_users(fetched)?;
        let page_from = recs.first().map(|m| m.ts.clone());
        let mut m = ctx.model.lock().unwrap();
        let joined = if !jumped && current(&m) && m.shows_latest(&id) {
            let arrived = m.arrivals(fetch, &recs);
            m.merge_latest(recs, page.has_more, cached_older, arrived)
        } else {
            Vec::new()
        };
        let resync = !ctx.sync_ok.load(Ordering::SeqCst);
        if !resync && matches!(m.status, Status::Offline | Status::Error(_)) {
            m.status = Status::Ready;
        }
        drop(m);
        // The cache now backs a window that reached the latest: it takes the window's rows.
        if let (Some(first), Some(to)) = (joined.first(), page_from) {
            let from = first.ts.clone();
            ctx.store
                .lock()
                .unwrap()
                .replace_range(&id, &joined, &from, &to)?;
        }
        Ok::<bool, SyncError>(resync)
    }
    .await;
    ctx.model.lock().unwrap().end_fetch(fetch);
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
/// cache. Prepended only while the shown rows still start there. `detached`: the rows were a
/// jumped window when the page was asked for, so it stays out of the cache.
async fn load_older<S: SlackSource + 'static>(
    ctx: Arc<Ctx<S>>,
    id: String,
    oldest: String,
    detached: bool,
) {
    let r = older_page(&ctx, &id, &oldest, detached).await;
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
    detached: bool,
) -> Result<(), SyncError> {
    let limit = HISTORY_LIMIT as u32;
    let page = match ctx
        .source
        .history_range(id, None, Some(oldest), false, limit)
        .await
    {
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
    // A jumped window is not joined to the cache: its pages stay out of it.
    let cached_older = if detached {
        false
    } else {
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
        // Joined to the cache meanwhile: this page is not in it, so older ones stay out too.
        m.window.active |= detached;
    }
    Ok(())
}

/// Shows the cached thread, then fetches all of it (D31) and stores it (D30).
pub(crate) async fn open_thread<S: SlackSource + 'static>(
    ctx: Arc<Ctx<S>>,
    channel: String,
    ts: String,
    seq: u64,
) {
    let cached = (|| -> Result<(), SyncError> {
        let msgs = ctx.store.lock().unwrap().thread_messages(&channel, &ts)?;
        ctx.known_users(authors(&msgs))?;
        ctx.model.lock().unwrap().thread = Some(Thread {
            channel: channel.clone(),
            root_ts: ts.clone(),
            messages: msgs.into(),
        });
        Ok(())
    })();
    if let Err(e) = cached {
        // The highlight of this open must not stay stuck.
        window::settle_thread(&mut ctx.model.lock().unwrap(), &channel, &ts, seq);
        return ctx.fail(e);
    }
    ctx.publish();
    let fetched = fetch_thread(&ctx, &channel, &ts).await;
    // The reply of a jump that the thread lacks, or a thread that went away, flashes nothing.
    window::settle_thread(&mut ctx.model.lock().unwrap(), &channel, &ts, seq);
    match fetched {
        Ok(()) => ctx.publish(),
        Err(e) => ctx.fail(e),
    }
}

/// Fetches all of thread `ts` (D31) and stores it (D30). Replies that arrive meanwhile stay.
pub(crate) async fn fetch_thread<S: SlackSource + 'static>(
    ctx: &Ctx<S>,
    channel: &str,
    ts: &str,
) -> Result<(), SyncError> {
    let fetch = ctx.model.lock().unwrap().begin_fetch(channel, Some(ts));
    let r = fetch_thread_inner(ctx, channel, ts, fetch).await;
    ctx.model.lock().unwrap().end_fetch(fetch);
    r
}

async fn fetch_thread_inner<S: SlackSource + 'static>(
    ctx: &Ctx<S>,
    channel: &str,
    ts: &str,
    fetch: u64,
) -> Result<(), SyncError> {
    let mut msgs = Vec::new();
    let mut seen = HashSet::new();
    let mut replies = 0;
    let mut cursor: Option<String> = None;
    let more = loop {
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
            _ => break page.has_more,
        }
    };
    let mut recs = records(channel, msgs);
    let mut kept = 0;
    recs.retain(|m| {
        let reply = m.ts != ts;
        kept += usize::from(reply);
        !reply || kept <= THREAD_CAP
    });
    // Stopped at the cap: replies after the newest kept one stay cached.
    let upto = (more || kept > THREAD_CAP).then(|| recs.last().map_or(ts, |m| m.ts.as_str()));
    let arrived = ctx.model.lock().unwrap().arrivals(fetch, &recs);
    let all: Vec<_> = recs.iter().chain(&arrived).cloned().collect();
    ctx.store
        .lock()
        .unwrap()
        .replace_thread(channel, ts, &all, upto)?;
    let missing = ctx.known_users(authors(&recs))?;
    let fetched = fetch_users(&ctx.source, missing).await?;
    ctx.add_users(fetched)?;
    let mut m = ctx.model.lock().unwrap();
    let arrived = m.arrivals(fetch, &recs);
    if let Some(t) = m.thread.as_mut().filter(|t| t.is(channel, ts)) {
        t.messages.set(recs);
        for rec in arrived {
            insert_sorted(&mut t.messages, rec);
        }
    }
    Ok(())
}

/// Whether the cache holds top-level messages of `id` older than `first`.
pub(crate) fn cached_before(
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
pub(crate) fn records(channel: &str, msgs: Vec<slack_api::Message>) -> Vec<MessageRecord> {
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
            files: m.files.into_iter().flatten().map(file_record).collect(),
        })
        .collect();
    recs.sort_by_key(|m| ts_num(&m.ts));
    recs
}

/// `users.info` for each id, at most [`USER_FETCHES`] in flight. A user that
/// cannot be fetched is skipped (shown by id); invalid auth stops everything.
pub(crate) async fn fetch_users<S: SlackSource + 'static>(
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

pub(crate) fn user_record(u: User) -> UserRecord {
    UserRecord {
        id: u.id,
        name: u.name,
        real_name: u.real_name.unwrap_or_default(),
        display_name: u.display_name.unwrap_or_default(),
        avatar_url: u.avatar_url.map(drop_token),
    }
}

/// A media URL without Slack's `t` file token query parameter: fetching sends the `d`
/// cookie, and a token must never reach SQLite or a cache key.
fn drop_token(url: String) -> String {
    let Ok(mut u) = url::Url::parse(&url) else {
        return url;
    };
    if !u.query_pairs().any(|(k, _)| k == "t") {
        return url;
    }
    let kept: Vec<(String, String)> = u
        .query_pairs()
        .filter(|(k, _)| k != "t")
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect();
    if kept.is_empty() {
        u.set_query(None);
    } else {
        u.query_pairs_mut().clear().extend_pairs(kept);
    }
    u.into()
}

pub(crate) fn file_record(f: slack_api::File) -> FileRecord {
    let thumbs = [
        (360, f.thumb_360, f.thumb_360_w, f.thumb_360_h),
        (480, f.thumb_480, f.thumb_480_w, f.thumb_480_h),
        (720, f.thumb_720, f.thumb_720_w, f.thumb_720_h),
    ]
    .into_iter()
    .filter_map(|(size, url, w, h)| {
        Some(ThumbRecord {
            size,
            url: drop_token(url?),
            w,
            h,
        })
    })
    .collect();
    FileRecord {
        id: f.id,
        name: f.name,
        title: f.title,
        mimetype: f.mimetype,
        filetype: f.filetype,
        size: f.size,
        url_private: f.url_private.map(drop_token),
        url_private_download: f.url_private_download.map(drop_token),
        thumbs,
        original_w: f.original_w,
        original_h: f.original_h,
    }
}

pub(crate) fn authors(msgs: &[MessageRecord]) -> BTreeSet<String> {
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

/// DMs and group DMs Slack lists open: in boot's `is_open` list or by their own `is_open`.
fn open_dms(boot: &UserBoot) -> impl Iterator<Item = &str> {
    let dms = boot.ims.iter().chain(&boot.mpims);
    let own = dms
        .filter(|c| c.is_open == Some(true))
        .map(|c| c.id.as_str());
    boot.is_open.iter().map(String::as_str).chain(own)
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
        .map(|c| conv_record(c, counts.get(c.id.as_str()).copied(), self_id))
        .collect();
    (convs, unexplained)
}

/// A sidebar conversation from Slack's, with its unread state from counts when known.
pub(crate) fn conv_record(
    c: &slack_api::Conversation,
    n: Option<&ConversationCounts>,
    self_id: &str,
) -> ConversationRecord {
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

    #[test]
    fn file_urls_drop_token_query() {
        let tok = |u: &str| Some(u.to_string());
        let f = file_record(slack_api::File {
            id: "F1".into(),
            url_private: tok("https://files.slack.com/files-pri/T1-F1/a.png?t=xoxe-1"),
            url_private_download: tok("https://files.slack.com/a.png?t=xoxe-1&dl=1"),
            thumb_360: tok("https://files.slack.com/a_360.png?t=xoxe-1"),
            ..slack_api::File::default()
        });
        assert_eq!(
            f.url_private.as_deref(),
            Some("https://files.slack.com/files-pri/T1-F1/a.png")
        );
        assert_eq!(
            f.url_private_download.as_deref(),
            Some("https://files.slack.com/a.png?dl=1")
        );
        assert_eq!(f.thumbs[0].url, "https://files.slack.com/a_360.png");
        let u = user_record(User {
            id: "U1".into(),
            name: "u".into(),
            real_name: None,
            display_name: None,
            is_bot: false,
            deleted: false,
            avatar_url: tok("https://avatars.slack-edge.com/a_72.png?t=xoxe-1"),
        });
        assert_eq!(
            u.avatar_url.as_deref(),
            Some("https://avatars.slack-edge.com/a_72.png")
        );
        // Untouched without a token, demo keys included.
        assert_eq!(drop_token("demo:image-wide".into()), "demo:image-wide");
        let plain = "https://files.slack.com/a.png?x=1&y=%20";
        assert_eq!(drop_token(plain.into()), plain);
    }
}
