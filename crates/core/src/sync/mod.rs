//! Cache-first sync on its own runtime thread, and the published view.

mod activity;
mod channels;
mod files;
mod full;
mod history;
mod later;
mod launch;
mod read_marks;
mod sections;
mod serve;
mod toast;
mod users;
mod views;
mod writes;

use crate::custom_emoji::CustomEmoji;
use crate::drafts::Unsaved;
use crate::jump::{JumpItem, JumpKind};
use crate::media::{DownloadState, MediaCache, MediaKey, MediaOptions, MediaState};
use crate::notify::Notification;
use crate::search_state::SearchView;
use crate::typing::TypingEntry;
use crate::view::{ChannelKind, MessageRow, SidebarSection, ThreadView};
use crate::window;
pub(crate) use activity::refresh_badge as refresh_activity_badge;
pub use channels::MPIM_MAX;
pub(crate) use full::{sync, sync_fresh};
pub(crate) use history::{fetch_history, fetch_thread, open_latest, open_thread};
pub(crate) use later::on_event as on_saved_event;
pub use launch::team_media_dir;
pub(crate) use sections::{
    SORT_PREF, insert_section, place, record as section_record, remove_section,
};
pub(crate) use serve::{Ctx, SyncError};
use slack_api::Presence;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
pub use toast::Toast;
pub(crate) use toast::ToastState;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
#[cfg(test)]
pub(crate) use users::file_record;
pub(crate) use users::{authors, conv_record, fetch_users, records, user_record};
pub(crate) use writes::toggle;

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
    /// Makes section `name` (D1), before Channels. With `with_channel`, that conversation
    /// moves into it once Slack gave the section's id. Ignored in fallback mode, as are the
    /// other section writes below.
    CreateSection {
        name: String,
        with_channel: Option<String>,
    },
    /// Renames custom section `id`.
    RenameSection {
        id: String,
        name: String,
    },
    /// Deletes custom section `id`; its conversations return to Channels or Direct messages.
    DeleteSection {
        id: String,
    },
    /// Moves conversation `channel` into section `section`, out of the one it shows in.
    MoveToSection {
        channel: String,
        section: String,
    },
    /// Moves `channel` into Starred, or out of it into Channels or Direct messages (D5).
    SetStarred {
        channel: String,
        starred: bool,
    },
    /// Collapses or expands one section; local only (D2), fallback mode included.
    SetCollapsed {
        section: String,
        collapsed: bool,
    },
    /// Collapses or expands every section (Option-click a header).
    SetAllCollapsed(bool),
    /// Sets the sidebar's `channel_sort` pref (D3), fallback mode included.
    SetSort(crate::view_sidebar::Sort),
    /// Marks message `ts` of `channel` and every later one unread (D12): the cursor moves to
    /// just before it, with the divider when open. Seeing the newest message does not mark it
    /// read again until the conversation is opened again; Esc ([`Command::MarkRead`]) does.
    MarkUnread {
        channel: String,
        ts: String,
    },
    /// Marks every conversation read at once; Slack hears of them one by one (D11). Shows a
    /// toast with [`Command::UndoMarkAllRead`].
    MarkAllRead,
    /// Within the toast's time: puts back the read state [`Command::MarkAllRead`] changed where
    /// nothing moved it since, and sends the old cursors.
    UndoMarkAllRead,
    /// Opens the previous place in the history (D15); recorded opens are not changed.
    Back,
    /// Opens the next place in the history.
    Forward,
    /// Shows view `kind` in place of the conversation, recorded in the history (D15), and
    /// loads it. `Home` shows the selected conversation again. Closes the search. While a view
    /// shows, no conversation counts as open: nothing auto-marks and notifications come as
    /// for a conversation that is not open.
    OpenView(crate::views::ViewKind),
    /// Unreads view: marks `channel` read (as [`Command::MarkRead`]) and drops its group.
    MarkGroupRead {
        channel: String,
    },
    /// Threads view: loads the next page, while [`crate::ThreadList::has_more`].
    LoadMoreThreads,
    /// Threads view: opens `channel` and the thread `ts` in its pane; a thread the view shows
    /// unread is marked read on Slack.
    OpenThreadFromView {
        channel: String,
        ts: String,
    },
    /// Activity view: loads the shown filter's next page, while
    /// [`crate::ActivityList::has_more`].
    LoadMoreActivity,
    /// Activity: marks item `key` read or unread at once, then on Slack; a failure puts it
    /// back and shows a toast.
    ActivityMarkRead {
        key: String,
        read: bool,
    },
    /// Activity: marks item `key` read and hides it until the app runs again (D8).
    ActivityClear {
        key: String,
    },
    /// Activity: marks item `key` read and opens its message, or for a thread its thread pane.
    OpenActivityItem {
        key: String,
    },
    /// Saves message `ts` of `channel` for later (D7), at once, then on Slack; shows a toast.
    /// Each write below puts the item back and shows a toast when Slack refuses it.
    SaveMessage {
        channel: String,
        ts: String,
    },
    UnsaveMessage {
        channel: String,
        ts: String,
    },
    /// Sets the reminder time (unix seconds) of a saved message, or clears it; saves an unsaved
    /// one with it. Nothing fires at that time (D7).
    SetDue {
        channel: String,
        ts: String,
        due: Option<i64>,
    },
    /// Marks a saved message complete: it leaves the Later list. The toast offers
    /// [`Command::UncompleteSaved`].
    CompleteSaved {
        channel: String,
        ts: String,
    },
    UncompleteSaved {
        channel: String,
        ts: String,
    },
    /// Later: leaves the view and opens the saved message, as [`Command::JumpToMessage`].
    OpenSavedItem {
        channel: String,
        ts: String,
    },
    /// Files view: downloads file `id` of the loaded list, as [`Command::Download`].
    DownloadViewFile {
        id: String,
    },
    /// Opens the channel browser (D14) on `query`, or changes its query. The team's public
    /// channels load once per run; [`ViewState::browser`] filters them here.
    BrowseChannels {
        query: String,
    },
    CloseBrowser,
    /// Joins `channel` and opens it, closing the browser. A refusal shows a toast.
    Join {
        channel: String,
    },
    /// Leaves `channel` at once: its row goes and, when it was open, the next sidebar row (else
    /// the one before) opens. A refusal puts the row back with a toast.
    Leave {
        channel: String,
    },
    /// Creates channel `name` (normalised as [`crate::normalize_channel_name`]) and opens it.
    /// [`ViewState::create_channel`] holds a refusal or invalid name for the modal.
    CreateChannel {
        name: String,
        private: bool,
    },
    /// The create modal closed: forgets its error.
    CloseCreateChannel,
    /// The new message picker's people for `query` (D13), in [`ViewState::people`]; a blank
    /// query lists nobody.
    PeopleSearch {
        query: String,
    },
    /// Opens the DM with one user, or the group DM with 2 to 8 (D13), new ones included.
    OpenDm {
        users: Vec<String>,
    },
    /// As [`Command::OpenDm`], then sends `text` to the opened conversation (blank text sends
    /// nothing). The new message pane's Send.
    OpenDmAndSend {
        users: Vec<String>,
        text: String,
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
    /// Slack's section list is known: sections can be created, renamed and moved into.
    /// False in fallback mode (D1).
    pub sections_editable: bool,
    /// The sidebar's row order (`channel_sort`).
    pub sort: crate::view_sidebar::Sort,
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
    /// The saved set load has ended, ready or failed: saved rows are final for the first frame.
    pub saved_loaded: bool,
    /// A short message over the window, such as a failed section write (P1); the core
    /// clears it after its time.
    pub toast: Option<Toast>,
    /// [`Command::Back`] and [`Command::Forward`] have somewhere to go (D15).
    pub can_back: bool,
    pub can_forward: bool,
    /// The pane view shown in place of the conversation; `None` shows the conversation. The
    /// same `Arc` until what it shows changes (P4).
    pub view: Option<Arc<crate::views::ViewData>>,
    /// The list shown in place of the channel sidebar (DMs, Activity, Later; D21); `None`
    /// shows the channel sidebar. A pane view may cover the conversation beside it. The same
    /// `Arc` until what it shows changes (P4).
    pub side: Option<Arc<crate::views::ViewData>>,
    /// The sidebar's top group: Unreads, Threads, Later.
    pub top_items: Vec<crate::views::TopItem>,
    /// Unread Activity items, for the rail's Activity badge: from the newest page of All.
    pub activity_unread: u32,
    /// The open channel browser. The same `Arc` until what it shows changes.
    pub browser: Option<Arc<crate::channels::Browser>>,
    /// The create channel modal's error and busy state; `None` before a create.
    pub create_channel: Option<crate::channels::CreateChannelState>,
    /// The new message picker's matches, best first.
    pub people: Vec<crate::channels::PersonRow>,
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

    /// The UI could not decode the bytes of `key`: it counts as failed, and is asked for
    /// again only after the retry interval, like a failed fetch.
    pub fn media_decode_failed(&self, key: &MediaKey) {
        self.shared.media.decode_failed(key);
    }

    /// Makes failed media due a retry. For tests.
    #[cfg(feature = "test-support")]
    #[doc(hidden)]
    pub fn expire_media_failures(&self) {
        self.shared.media.expire_failures();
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
