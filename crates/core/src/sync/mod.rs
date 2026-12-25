//! Cache-first sync on its own runtime thread, and the published view.

mod absent;
mod ac;
mod activity;
mod availability;
mod back;
mod bookmark_command;
mod bookmarks;
mod channel_admin;
mod channel_admin_command;
mod channel_files;
mod channels;
mod closed_dms;
mod command;
mod content_records;
mod ctx;
mod details;
pub(crate) mod dialogs;
mod display;
mod dnd;
mod element_records;
mod emoji;
mod files;
mod full;
mod gifs;
mod groups;
mod history;
mod interact;
mod later;
mod launch;
mod link_open;
mod mute;
mod new_message;
mod notify;
mod options;
mod outgoing;
mod people;
mod pins;
mod posted;
mod pref_writes;
mod presence;
mod profile;
mod profile_full;
mod read_marks;
mod recording;
mod reread;
mod scheduled;
mod scheduled_command;
mod section_layout;
mod section_list;
mod section_queue;
mod section_writes;
mod sections;
mod sent;
mod side_choices;
mod sidebar_filter;
pub(crate) use sidebar_filter::FilterChoices;
mod pdf;
mod serve;
mod share;
pub(crate) mod slash;
mod snippet;
mod status;
mod text_files;
mod toast;
mod unfurl;
mod uploads;
mod user_store;
mod users;
mod views;
mod vip;
pub(crate) use vip::name_people as name_vips;
mod writes;

use crate::custom_emoji::CustomEmoji;
use crate::drafts::Unsaved;
use crate::jump::{JumpItem, JumpKind};
use crate::media::{DownloadState, MediaCache, MediaKey, MediaOptions, MediaState};
use crate::notify::Notification;
use crate::search_tabs::SearchView;
use crate::seq_list::SeqList;
use crate::typing::TypingEntry;
use crate::uploads::RecordingOutcome;
use crate::view::{ChannelKind, ChannelRow, MessageRow, SidebarSection, ThreadView};
pub(crate) use ac::refresh_groups;
pub(crate) use activity::refresh_badge as refresh_activity_badge;
pub use availability::Availability;
pub use bookmark_command::BookmarkCommand;
pub(crate) use bookmarks::on_event as on_bookmark_event;
pub(crate) use channel_admin::{on_archived, on_deleted};
pub use channel_admin_command::ChannelAdminCommand;
pub(crate) use channel_files::changed as channel_files_changed;
pub use channels::MPIM_MAX;
pub(crate) use channels::{load_channel_list, load_known};
pub(crate) use closed_dms::{
    ClosedDms, closed_elsewhere, counts_arrived, message_arrived, opened_elsewhere,
    opening as opening_dm,
};
pub use command::Command;
pub(crate) use details::{on_member, on_note_message, on_open as details_on_open, on_renamed};
pub(crate) use dnd::refresh as refresh_dnd;
pub(crate) use full::{sync_fresh, sync_or_limit};
pub(crate) use history::{fetch_history_or_limit, fetch_thread, open_thread, thread_fetch_failed};
pub use interact::APP_ACTIONS_AVAILABLE;
#[cfg(feature = "test-support")]
pub use launch::team_media_dir;
pub(crate) use pins::{on_added as on_pin_added, on_removed as on_pin_removed};
pub(crate) use posted::file_event;
pub(crate) use pref_writes::store_shown;
pub(crate) use presence::{read as read_presence, reported as presence_reported};
pub(crate) use profile_full::changed as full_profile_changed;
pub(crate) use read_marks::send_wishes;
pub(crate) use reread::{List, on_connect as reread_on_connect, trigger as reread};
pub use scheduled::SCHEDULING_AVAILABLE;
pub use scheduled_command::ScheduledCommand;
pub(crate) use sent::Sent;
mod files_command;
pub use emoji::EmojiAddCommand;
pub(crate) use emoji::changed as emoji_changed;
pub use files_command::FilesCommand;
pub use pdf::PdfCommand;
pub(crate) use pdf::Pdfs;
pub(crate) use section_layout::{forget as forget_section, seen as sections_seen};
pub(crate) use section_list::{PENDING, insert_section, place, remove_section, starred};
pub(crate) use section_queue::{
    HeldMap, HeldNames, heard as section_heard, name_heard as section_name_heard, section_gone,
};
pub(crate) use sections::{SORT_PREF, record as section_record, store_list as store_sections};
pub(crate) use serve::{Ctx, SyncError};
pub use share::ForwardTarget;
pub(crate) use share::targets as forward_targets;
use slack_api::Presence;
pub use snippet::SnippetCommand;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
pub use text_files::TextFilesCommand;
pub use toast::Toast;
pub(crate) use toast::ToastState;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
pub(crate) use unfurl::remove_attachment;
pub(crate) use uploads::local_media;
pub(crate) use users::{
    authors, conv_record, drop_token, fetch_users, file_record, records, user_record,
};
pub use vip::VipCommand;
pub(crate) use writes::{spelled, toggle};

/// Messages fetched and shown per conversation.
pub(crate) const HISTORY_LIMIT: usize = 100;
/// Replies asked for per `conversations.replies` page.
const THREAD_PAGE: u32 = 200;
/// Most replies a thread loads (D31).
const THREAD_CAP: usize = 1000;
/// Most `users.info` requests in flight at once.
const USER_FETCHES: usize = 4;
/// How long the newest message must stay in view before it counts as read (D9).
pub(crate) const VIEWED_DELAY: std::time::Duration = std::time::Duration::from_secs(1);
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

    /// The saved session could not be read: nothing tries again by itself.
    pub fn session_unreadable(&self) -> bool {
        matches!(self, Status::Error(e) if e == KEYCHAIN_UNREADABLE)
    }

    /// There is a session, as far as known.
    pub fn signed_in(&self) -> bool {
        !matches!(self, Status::SignedOut { .. } | Status::NoSession)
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
    /// The whole sidebar's filter.
    pub show: crate::view_sidebar::Show,
    /// Muted conversations without a mention are not drawn.
    pub hide_muted: bool,
    pub selected: Option<String>,
    /// The open channel and the open thread's, by id, as a mention of everyone sees them.
    pub audiences: HashMap<String, crate::send_check::Audience>,
    /// The invite the member check's question started.
    pub absent_invite: crate::AbsentInvite,
    /// The conversation or thread whose load failed last, by composer key, and a count that
    /// tells a new failure from a seen one.
    pub failed_load: Option<(String, u64)>,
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
    /// What VoiceOver calls the message pane: the title, or "Messages" when nothing is open.
    pub pane_label: String,
    /// The open thread pane.
    pub thread: Option<ThreadView>,
    /// Show "Connecting to Slack": the live connection has been down for 3 s (D21).
    pub connecting_banner: bool,
    /// Downloads by file id.
    pub downloads: HashMap<String, DownloadState>,
    /// The Files view's filters and paging; its rows are in [`ViewState::view`].
    pub files_bar: crate::FilesBar,
    /// The open conversation's tab.
    pub channel_tab: crate::ChannelTab,
    /// The list of its "Files and links" tab while that shows.
    pub channel_files: Option<Arc<crate::ChannelFilesView>>,
    /// The clip of the last [`Command::LoadClip`]; `None` before one and after
    /// [`Command::CancelClip`]. One at a time.
    pub clip_load: Option<crate::media::ClipLoad>,
    /// A downloads folder is set: without one every download would fail.
    pub can_download: bool,
    /// The team's custom emoji, for the picker.
    pub custom_emoji: Arc<CustomEmoji>,
    /// The "Add emoji" dialog's data.
    pub emoji_add: crate::EmojiAddView,
    /// Composer drafts by [`composer_key`], as last edited. Shared until a draft changes.
    pub drafts: Arc<HashMap<String, String>>,
    /// What mention pills in the composer say. The same `Arc` until a name changes.
    pub pill_names: Arc<crate::PillNames>,
    /// Conversations by when they were last opened, most recent first.
    pub recents: Vec<String>,
    /// Searches typed in this workspace, newest first (private: never log them).
    pub searches: Vec<String>,
    /// Your user id; `None` until known.
    pub self_id: Option<String>,
    /// Your name as the names setting shows it; empty until your profile is loaded.
    pub self_name: String,
    /// Your presence; `None` until Slack says.
    pub self_presence: Option<Presence>,
    /// You set yourself as away by hand; false when away only for being idle, or unknown.
    pub self_away: bool,
    /// Your avatar, for the rail.
    pub self_avatar: Option<MediaKey>,
    /// The letter the rail tile shows until the avatar is there.
    pub self_initial: String,
    /// The open direct message's person is active or away (the header dot).
    pub selected_presence: Option<Presence>,
    /// The person of the open direct message.
    pub selected_peer: Option<String>,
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
    /// Where the list scrolls to after a day jump ([`Command::JumpToDate`]); a new `seq` is a
    /// new scroll. Cleared when a conversation opens.
    pub day_scroll: Option<crate::window::DayScroll>,
    /// The unread messages of the open conversation: the app shows a bar while the first one
    /// is above what is on screen.
    pub unread_bar: Option<crate::unread_bar::UnreadBar>,
    /// A conversation is unread that [`Command::MarkAllRead`] would mark.
    pub any_unread: bool,
    /// A reconnect brought missed messages: once these rows are laid out, the app reports the
    /// ones on screen ([`Command::RowsShown`]). A new value asks again.
    pub rows_asked: Option<u64>,
    /// When the open conversation was created, in unix seconds, once its facts are read.
    pub channel_created: Option<i64>,
    /// The saved set load has ended, ready or failed: saved rows are final for the first frame.
    pub saved_loaded: bool,
    /// Slack's saved list is in (a failed load sets only `saved_loaded`): the publish that turns
    /// this on marks rows saved that nobody just toggled.
    pub saved_arrived: bool,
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
    /// The add people picker's matches, best first.
    pub add_people: Vec<crate::channels::AddPersonRow>,
    /// Pending files by [`composer_key`]; a composer without any has no entry. The same `Arc`
    /// until a strip changes.
    pub pending_files: Arc<HashMap<String, crate::uploads::PendingStrip>>,
    /// The snippet of each composer ([`composer_key`]) that is being sent or was; one without
    /// an entry has none. The same `Arc` until one changes.
    pub snippets: Arc<HashMap<String, crate::SnippetSend>>,
    /// The text file of the large view, between [`TextFilesCommand::Open`] and
    /// [`TextFilesCommand::Close`].
    pub text_view: Option<crate::TextView>,
    /// The PDF of the large view, between [`PdfCommand::Open`] and [`PdfCommand::Close`].
    pub pdf_view: Option<crate::PdfView>,
    /// The files deleted this run. One in the large view stays shown, but nothing more can be
    /// asked of it.
    pub deleted_files: Arc<HashSet<String>>,
    /// The large view can show PDFs on this system ([`FileRow::pdf`]).
    pub can_view_pdf: bool,
    /// The sends with files and slash commands that failed, oldest first: put each one's
    /// text back into its composer once, by `seq`.
    pub composer_restores: Arc<Vec<crate::uploads::ComposerRestore>>,
    /// How the sends of recordings ended, oldest first, the last one of each recording: handle
    /// each once, by `seq`, then say so with [`Core::recordings_seen`].
    pub recordings_sent: Arc<Vec<crate::uploads::RecordingOutcome>>,
    /// How the New message pane's last Send ended ([`Command::OpenDmAndSendDoc`]).
    pub new_message: Option<crate::uploads::NewMessageOutcome>,
    /// The edits Slack refused, with what was typed: an edit of such a message starts from it.
    pub failed_edits: Arc<Vec<crate::failed_edits::FailedEdit>>,
    /// (channel, ts) of the messages with an edit Slack has not answered: their rows may
    /// say what it has not taken.
    pub unconfirmed_edits: Arc<Vec<(String, String)>>,
    /// Your status while it has an emoji or text and has not ended (profile menu).
    pub self_status: Option<crate::status::SelfStatus>,
    /// What the Set status dialog draws besides [`ViewState::self_status`].
    pub status_dialog: crate::StatusDialog,
    /// The open profile popover. Built at each publish, so its local time follows the clock
    /// (a publish each minute while it is open).
    pub profile: Option<crate::profile::ProfileView>,
    /// The open full profile. Its edit form is taken from it once, with
    /// [`crate::FullProfileView::edit_form`].
    pub full_profile: Option<crate::FullProfileView>,
    /// The last save of your profile that was answered, also with the dialog closed.
    pub profile_saved: Option<crate::SaveAnswer>,
    /// The open group dialog.
    pub group: Option<crate::GroupView>,
    /// The pinned list of the open channel once [`Command::LoadPins`] asked for it; the app
    /// shows it in its popover.
    pub pins: Option<crate::pins::PinsView>,
    /// The open channel's bookmarks in rank order, a folder with its own (D14).
    pub bookmarks: Arc<Vec<crate::bookmarks::BookmarkRow>>,
    /// The result of the last add, add folder or edit of a [`BookmarkCommand`]; `None` before one.
    pub bookmark_add: Option<crate::bookmarks::BookmarkAdd>,
    /// The bookmark and channel settings Slack takes from this app.
    pub switches: crate::ChannelSwitches,
    /// The forward modal's destinations for the last [`Command::ForwardQuery`], best first;
    /// empty before one.
    pub forward_targets: Vec<ForwardTarget>,
    /// The quick reaction chips (D19): three, or none when they are not shown.
    pub quick_reactions: Vec<crate::EmojiRef>,
    /// The skin tone new emoji take (2 to 6), `None` for none.
    pub skin_tone: Option<u8>,
    /// What the composer lists draw from, for the open conversation. The same `Arc` until it
    /// changes.
    pub autocomplete: Arc<crate::autocomplete::AcData>,
    /// The answer to the last [`Command::AutocompleteSearch`].
    pub autocomplete_search: Option<Arc<crate::autocomplete::AcSearchResult>>,
    /// The last `/collapse` or `/expand`: the app folds or opens every picture of its
    /// conversation once per new `seq`.
    pub fold_all: Option<crate::image_fold::FoldAll>,
    /// What the GIF picker shows; `None` before the first [`Command::SearchGifs`].
    pub gifs: Option<Arc<crate::gifs::GifResults>>,
    /// The workspace has the GIF picker on: the app offers it only then.
    pub gifs_allowed: bool,
    /// The last `/gif`: the app opens the picker once per new `seq`.
    pub gif_open: Option<crate::gifs::GifOpen>,
    /// Scheduled messages in all conversations; loaded at launch and after each schedule write.
    pub scheduled_count: usize,
    /// Scheduled messages in the selected conversation.
    pub scheduled_in_channel: usize,
    /// The last [`ScheduledCommand::Schedule`] that succeeded: the app clears that composer once per
    /// new `seq`.
    pub composer_cleared: Option<crate::scheduled::ComposerCleared>,
    /// Lines only you see in the open conversation, oldest first: command replies and
    /// errors, and ephemeral messages from apps. Those with a `thread` belong to that
    /// thread's pane, the rest to the list. [`Command::DismissEphemeral`] removes one.
    pub ephemerals: Vec<crate::slash::EphemeralRow>,
    /// The open menu of an app's control. It closes when that control changes or leaves the
    /// screen. The same `Arc` until what it shows changes.
    pub control_menu: Option<Arc<crate::interact::menu::OpenMenu>>,
    /// The dialog an app opened, the top one of a stack. The same `Arc` until it changes. Its
    /// controls are used with [`Command::UseControl`] and their menus with
    /// [`Command::SearchControlOptions`], as in messages.
    pub dialog: Option<Arc<crate::dialogs::view_data::DialogView>>,
    /// Counts `/status` without text: the app opens the Set status modal once per new value.
    pub open_status_seq: u64,
    /// The open conversation's topic for the header; empty until its facts were read.
    pub channel_topic: String,
    /// The open conversation's kind, from the conversation itself (a closed DM opened from
    /// search has no sidebar row).
    pub selected_kind: Option<crate::ChannelKind>,
    /// The open conversation's people for the header: count, and first faces once known.
    pub header_people: crate::HeaderPeople,
    /// The open conversation details modal; `None` when closed.
    pub details: Option<crate::DetailsView>,
    /// The open conversation's bell; `None` when none is open.
    pub bell: Option<crate::ChannelBell>,
    /// Preferences > Notifications.
    pub notify_pane: crate::NotifyPane,
    /// Preferences > VIP.
    pub vip: crate::VipView,
    /// The profile menu's Pause notifications rows, and Resume while snoozed.
    pub dnd_menu: crate::DndMenu,
    /// Do Not Disturb holds notifications now (a snooze or the schedule): the zzz badge on
    /// your avatar.
    pub dnd_badge: bool,
    /// Stands in for the composer of an open channel you are not in, or an archived one.
    pub composer_bar: Option<crate::ComposerBar>,
    /// Ids of the conversations that can be opened, in the sidebar or not.
    pub conversations: Arc<HashSet<String>>,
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
    /// Conversation `id` can be opened: you are in it, or visiting it.
    pub fn has_conversation(&self, id: &str) -> bool {
        self.conversations.contains(id)
    }

    /// What was typed in the refused edit of message `ts`, if one is kept.
    pub fn failed_edit(&self, channel: &str, ts: &str) -> Option<&crate::failed_edits::FailedEdit> {
        let mut kept = self.failed_edits.iter();
        kept.find(|f| f.channel == channel && f.ts == ts)
    }

    /// Whether an edit of message `ts` is still on its way.
    pub fn edit_unconfirmed(&self, channel: &str, ts: &str) -> bool {
        let mut pending = self.unconfirmed_edits.iter();
        pending.any(|(c, t)| c == channel && t == ts)
    }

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
        jump_items_of(&self.sections)
    }
}

/// `r` as the switcher lists it.
pub(crate) fn jump_item(r: &ChannelRow) -> JumpItem {
    JumpItem {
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
        second_name: r.second_name.clone(),
        search_name: r.search_name.clone(),
        members: r.member_count,
        last_message: r.last_message.clone(),
        aliases: r.aliases.clone(),
    }
}

/// [`ViewState::jump_items`] of `sections`.
pub(crate) fn jump_items_of(sections: &[SidebarSection]) -> Vec<JumpItem> {
    sections
        .iter()
        .flat_map(|s| &s.rows)
        .map(jump_item)
        .collect()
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
    /// Behind [`Core::take_announcement`]. A leaf lock.
    announcements: Mutex<crate::announce::Announcements>,
    /// Drafts sent and not on disk yet, for [`Core::flush_drafts`].
    unsaved: Unsaved,
    /// [`Command::SignOut`] ran: every later publish keeps that status, and no draft is
    /// written to the team's cache any more. Set while holding [`Unsaved::lock_disk`].
    signed_out: AtomicBool,
    /// Loads the shell draws from that have not ended (see [`Core::pending_loads`]). Not part
    /// of the view: counting one publishes nothing.
    pending_loads: AtomicU32,
    /// [`ViewState::recordings_sent`]. Here, not in the model: a core with no session or
    /// signed out answers too. A leaf lock.
    recordings_sent: Mutex<SeqList<RecordingOutcome>>,
    /// Behind [`Core::bell`]; unset without a session.
    bells: OnceLock<Box<sidebar_filter::Bells>>,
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

    fn publish(&self, v: ViewState) {
        self.store_view(v);
        (self.on_change)();
    }

    /// Makes `v` the current view, without telling the UI.
    fn store_view(&self, v: ViewState) {
        self.fill(&mut self.view.lock().unwrap(), v);
    }

    /// Publishes the shown view again with `change` made to it: for whoever has no model to
    /// build one from. No other view is stored in between.
    fn republish(&self, change: impl FnOnce(&mut ViewState)) {
        {
            let mut view = self.view.lock().unwrap();
            let mut v = ViewState::clone(&view);
            change(&mut v);
            self.fill(&mut view, v);
        }
        (self.on_change)();
    }

    /// Stores `v` in the locked `view`. The recordings are read under that lock: else a list
    /// read earlier can be stored last and miss an answer.
    fn fill(&self, view: &mut Arc<ViewState>, mut v: ViewState) {
        v.can_download = self.media.downloads.available();
        v.can_view_pdf = self.media.pdf.available;
        v.recordings_sent = self.recordings_sent.lock().unwrap().list();
        *view = Arc::new(v);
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
        first.can_download = media.downloads.available();
        first.can_view_pdf = media.pdf.available;
        let (tx, rx) = unbounded_channel();
        let shared = Arc::new(Shared {
            view: Mutex::new(Arc::new(first)),
            on_change: Box::new(on_change),
            media: MediaCache::new(media),
            flush_ticket: AtomicU64::new(0),
            flushed: (Mutex::new(0), Condvar::new()),
            notifications: Mutex::default(),
            announcements: Mutex::default(),
            unsaved: Unsaved::default(),
            signed_out: AtomicBool::new(false),
            pending_loads: AtomicU32::new(0),
            recordings_sent: Mutex::default(),
            bells: OnceLock::new(),
        });
        (Core { shared, tx }, rx)
    }

    /// How many loads the shell draws from have not ended: the channel facts, pins and
    /// bookmarks of the open conversation, the stars, the scheduled and Activity counts, the
    /// open itself and the mark as read that viewing it starts. A load that fails ends too. Zero once everything asked for arrived or
    /// failed (`--snap --settle` waits for it). Read without a publish.
    pub fn pending_loads(&self) -> u32 {
        self.shared.pending_loads.load(Ordering::SeqCst)
    }

    /// The bell of any conversation, as the header's, without a publish; `None` without a
    /// session.
    pub fn bell(&self, channel: &str) -> Option<crate::ChannelBell> {
        self.shared.bells.get()?(channel)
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

    /// The UI decoded the bytes of `key`: a decode failure before it no longer counts.
    pub fn media_decoded(&self, key: &MediaKey) {
        self.shared.media.decoded(key);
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

    /// What arrived on screen since the last call, to say aloud: the message, or how many.
    /// Call it on every wake.
    pub fn take_announcement(&self) -> Option<String> {
        self.shared.announcements.lock().unwrap().take()
    }

    /// The chosen download folder changed: publishes [`ViewState::can_download`] anew.
    pub fn downloads_folder_changed(&self) {
        self.shared.republish(|_| {});
    }

    pub fn send(&self, cmd: Command) {
        if let Command::SaveDraft { key, text } = &cmd {
            self.shared.unsaved.edited(key, text);
        }
        // The ask is recorded here, not when the sync thread reaches it, so the UI never sees
        // "not asked" for a key it just asked for. Loading, ready or recently failed: nothing to do.
        if let Command::LoadMedia(key) = &cmd
            && !self.shared.media.begin(key)
        {
            return;
        }
        // Fails only once the sync thread is gone: only a recording still wants an answer.
        if let Err(unsent) = self.tx.send(cmd) {
            recording::refuse_signed_out(&self.shared, unsent.0);
        }
    }

    /// The app handled every [`ViewState::recordings_sent`] up to `seq`: they are dropped from
    /// the views to come.
    pub fn recordings_seen(&self, seq: u64) {
        let mut outcomes = self.shared.recordings_sent.lock().unwrap();
        outcomes.retain(|o| o.seq > seq);
    }

    /// Writes the drafts still waiting out their delay, after every command sent before it, and
    /// deletes the refused-share files left in the strips (see [`Command::FlushDrafts`]).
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
