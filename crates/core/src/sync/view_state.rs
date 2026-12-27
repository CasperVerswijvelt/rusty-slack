//! The published view and the session status it carries.

#[cfg(doc)]
use super::{BookmarkCommand, Command, PdfCommand, ScheduledCommand, TextFilesCommand};
use super::{ForwardTarget, KEYCHAIN_UNREADABLE, Toast};
use crate::custom_emoji::CustomEmoji;
use crate::jump::{JumpItem, JumpKind};
use crate::media::{DownloadState, MediaKey};
use crate::search_tabs::SearchView;
use crate::typing::TypingEntry;
use crate::view::{ChannelKind, ChannelRow, MessageRow, SidebarSection, ThreadView};
use slack_api::Presence;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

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
    /// The paging before the first of `messages`; `failed` leaves `has_older` false while
    /// [`Command::LoadOlder`] may ask again.
    pub older: crate::PageState,
    /// The newest sent message of the signed-in user among `messages`.
    pub last_own_ts: Option<String>,
    /// Slack sent the newest messages of the open conversation, and `messages` reach them.
    pub latest_known: bool,
    /// The newest message `+:emoji:` in the box reacts to; `None` while `latest_known` is not.
    pub latest_ts: Option<String>,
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
    /// Messages whose "Download all" runs, by channel and ts.
    pub download_batches: HashSet<(String, String)>,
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
    /// The paging after the last of `messages`.
    pub newer: crate::PageState,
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
    /// Reminders of open saved items that are due or overdue: the Later item's red count.
    pub later_due: u32,
    /// The open channel browser. The same `Arc` until what it shows changes.
    pub browser: Option<Arc<crate::channels::Browser>>,
    /// The create channel modal's error and busy state; `None` before a create.
    pub create_channel: Option<crate::channels::CreateChannelState>,
    /// The new message picker's matches, best first.
    pub people: Vec<crate::channels::PersonRow>,
    /// The query `people` answers.
    pub people_for: String,
    /// The add people picker's matches, best first.
    pub add_people: Vec<crate::channels::AddPersonRow>,
    /// The query `add_people` answers.
    pub add_people_for: String,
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
    /// How many messages [`Command::TakeBack`] deleted: one more says so, its text is in
    /// [`ViewState::composer_restores`].
    pub taken_back: u64,
    /// How the sends of recordings ended, oldest first, the last one of each recording: handle
    /// each once, by `seq`, then say so with [`Core::recordings_seen`].
    pub recordings_sent: Arc<Vec<crate::uploads::RecordingOutcome>>,
    /// How the New message pane's last Send ended ([`Command::OpenDmAndSendDoc`]).
    pub new_message: Option<crate::uploads::NewMessageOutcome>,
    /// A New message Send an earlier run left before its conversation opened, or empty when
    /// only files waited in the pane: the pane opens with it, once.
    pub new_message_kept: Option<Arc<crate::unsent::KeptNewMessage>>,
    /// The edits an earlier run left open, the last one typed in first: taken once.
    pub kept_edits: Arc<Vec<crate::KeptEdit>>,
    /// The edits Slack refused, with what was typed: an edit of such a message starts from it.
    pub failed_edits: Arc<Vec<crate::failed_edits::FailedEdit>>,
    /// Why Slack refused the failed messages that have a reason, by local id.
    pub send_errors: Arc<std::collections::HashMap<u64, String>>,
    /// What was typed in forms Slack did not take: a form opens with it.
    pub refused_forms: Arc<std::collections::HashMap<crate::FormKey, crate::FormText>>,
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
    /// The forward modal's destinations for the last [`ShareCommand::Query`], best first;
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
    /// The last command that opens something ([`crate::SlashOpen`]).
    pub slash_open: Option<crate::slash::SlashOpened>,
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
    /// What the other person of the open DM is up to, above its message box.
    pub dm_notice: Option<crate::DmNotice>,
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
    /// Mentions over every conversation, muted ones included.
    pub mentions: u32,
    /// Due and overdue reminders.
    pub reminders: u32,
}

impl RailBadge {
    /// The red count, which wins over the dot.
    pub fn count(self) -> u32 {
        self.mentions.saturating_add(self.reminders)
    }
}

impl ViewState {
    /// Conversation `id` can be opened: you are in it, or visiting it.
    pub fn has_conversation(&self, id: &str) -> bool {
        self.conversations.contains(id)
    }

    /// What was typed in the refused form `key`, if it is kept.
    pub fn refused_form(&self, key: &crate::FormKey) -> Option<&crate::FormText> {
        self.refused_forms.get(key)
    }

    /// A failed message's screen reader label with why it was not sent.
    pub fn send_label(&self, label: String, local_id: Option<u64>) -> String {
        match local_id.and_then(|id| self.send_errors.get(&id)) {
            Some(why) => format!("{}. {why}", label.trim_end_matches('.')),
            None => label,
        }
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
            reminders: self.later_due,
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
