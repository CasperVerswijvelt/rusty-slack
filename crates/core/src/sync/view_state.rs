//! The published view and the session status it carries.

#[cfg(doc)]
use super::{BookmarkCommand, Command, PdfCommand, ScheduledCommand, TextFilesCommand};
use super::{ConvView, ForwardTarget, KEYCHAIN_UNREADABLE, Toast};
use crate::custom_emoji::CustomEmoji;
use crate::jump::{JumpItem, JumpKind};
use crate::media::{DownloadState, MediaKey};
use crate::search_tabs::SearchView;
use crate::typing::TypingEntry;
use crate::view::{ChannelKind, ChannelRow, SidebarSection};
use slack_api::Presence;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::ops::{Deref, DerefMut};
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
    /// The main window's open conversation; `ViewState` derefs to it.
    pub open: ConvView,
    /// The conversations open beside it by channel ([`super::WindowCommand::Open`]).
    pub extra: BTreeMap<String, Arc<ConvView>>,
    /// The open channels and those of the open threads, by id, as a mention of everyone sees them.
    pub audiences: HashMap<String, crate::send_check::Audience>,
    /// The conversation or thread whose load failed last, by composer key, and a count that
    /// tells a new failure from a seen one.
    pub failed_load: Option<(String, u64)>,
    /// Show "Connecting to Slack": the live connection has been down for 3 s (D21).
    pub connecting_banner: bool,
    /// Downloads by file id.
    pub downloads: HashMap<String, DownloadState>,
    /// Messages whose "Download all" runs, by channel and ts.
    pub download_batches: HashSet<(String, String)>,
    /// The Files view's filters and paging; its rows are in [`ViewState::view`].
    pub files_bar: crate::FilesBar,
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
    /// Who is typing, in every conversation; [`ViewState::typing_line`] words it.
    pub typing: Vec<TypingEntry>,
    /// The open search; `None` when closed.
    pub search: Option<SearchView>,
    /// A conversation is unread that [`Command::MarkAllRead`] would mark.
    pub any_unread: bool,
    /// What "Clean up your channel list" lists from, while it is open.
    pub cleanup: Option<Arc<crate::CleanupData>>,
    /// Channels it confirmed are still being left or muted.
    pub cleanup_run: Option<crate::CleanupProgress>,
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
    /// Which navigation selected the open conversation, as [`crate::Core::navigations`] counts
    /// them. A selection nobody asked for keeps the number of the last navigation.
    pub selected_by: u64,
    /// The pane view shown in place of the conversation; `None` shows the conversation. The
    /// same `Arc` until what it shows changes (P4).
    pub view: Option<Arc<crate::views::ViewData>>,
    /// The list shown in place of the channel sidebar (DMs, Activity, Later; D21); `None`
    /// shows the channel sidebar. A pane view may cover the conversation beside it. The same
    /// `Arc` until what it shows changes (P4).
    pub side: Option<Arc<crate::views::ViewData>>,
    /// The sidebar's top group: Unreads, Threads, Later.
    pub top_items: Vec<crate::views::TopItem>,
    /// The ones hidden from the sidebar: the rail's More menu lists them.
    pub hidden_top_items: Vec<crate::views::TopItem>,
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
    /// The last pasted list or group looked up.
    pub add_people_many: Option<crate::PeopleMany>,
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
    /// The `ts` of the messages deleted this run: a row that only left the list is not in it.
    pub deleted_messages: Arc<HashSet<String>>,
    /// The large view can show PDFs on this system ([`FileRow::pdf`]).
    pub can_view_pdf: bool,
    /// The sends with files and slash commands that failed, oldest first: put each one's
    /// text back into its composer once, by `seq`.
    pub composer_restores: Arc<Vec<crate::uploads::ComposerRestore>>,
    /// The saved drafts of each composer that has any, by its key.
    pub saved_drafts: Arc<HashMap<String, crate::SavedBox>>,
    /// The swaps the disk refused, oldest first: give each box its text back once, by `seq`,
    /// then say so with [`crate::SavedDraftCommand::Reverted`].
    pub draft_reverts: Arc<Vec<crate::DraftRevert>>,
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
    /// The result of the last add, add folder or edit of a [`BookmarkCommand`]; `None` before one.
    pub bookmark_add: Option<crate::bookmarks::BookmarkAdd>,
    /// The bookmark and channel settings Slack takes from this app.
    pub switches: crate::ChannelSwitches,
    /// The forward modal's destinations for the last [`ShareCommand::Query`], best first;
    /// empty before one.
    pub forward_targets: Vec<ForwardTarget>,
    /// The quick reaction chips (D19): three, or none when they are not shown.
    pub quick_reactions: Vec<crate::EmojiRef>,
    /// The emoji you use most, ranked, without skin tone: the picker's first section.
    pub frequent_emoji: Arc<[crate::EmojiRef]>,
    /// The skin tone new emoji take (2 to 6), `None` for none.
    pub skin_tone: Option<u8>,
    /// The answer to the last [`Command::AutocompleteSearch`].
    pub autocomplete_search: Option<Arc<crate::autocomplete::AcSearchResult>>,
    /// The last `/collapse` or `/expand`: the app folds or opens every picture of its
    /// conversation once per new `seq`.
    pub fold_all: Option<crate::image_fold::FoldAll>,
    /// What the GIF picker shows; `None` before the first [`crate::GifCommand::Search`].
    pub gifs: Option<Arc<crate::gifs::GifResults>>,
    /// The workspace has the GIF picker on: the app offers it only then.
    pub gifs_allowed: bool,
    /// The last `/gif`: the app opens the picker once per new `seq`.
    pub gif_open: Option<crate::gifs::GifOpen>,
    /// Scheduled messages in all conversations; loaded at launch and after each schedule write.
    pub scheduled_count: usize,
    /// The last [`ScheduledCommand::Schedule`] that succeeded: the app clears that composer once per
    /// new `seq`.
    pub composer_cleared: Option<crate::scheduled::ComposerCleared>,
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
    /// The open conversation details modal; `None` when closed.
    pub details: Option<crate::DetailsView>,
    /// Preferences > Notifications.
    pub notify_pane: crate::NotifyPane,
    /// Preferences > VIP.
    pub vip: crate::VipView,
    /// The profile menu's Pause notifications rows, and Resume while snoozed.
    pub dnd_menu: crate::DndMenu,
    /// Do Not Disturb holds notifications now (a snooze or the schedule): the zzz badge on
    /// your avatar.
    pub dnd_badge: bool,
    /// Ids of the conversations that can be opened, in the sidebar or not.
    pub conversations: Arc<HashSet<String>>,
    /// The conversation "Reopen last closed window" opens; `None`: there is none.
    pub reopen_window: Option<String>,
}

/// So `view.messages` is the main window's open conversation.
impl Deref for ViewState {
    type Target = ConvView;

    fn deref(&self) -> &ConvView {
        &self.open
    }
}

impl DerefMut for ViewState {
    fn deref_mut(&mut self) -> &mut ConvView {
        &mut self.open
    }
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
    /// This view for a window that shows only `open`: what the main window shows in place of its
    /// conversation or over it is left out. A large view reads its file's text or page by id.
    pub fn for_window(&self, open: ConvView) -> ViewState {
        ViewState {
            open,
            extra: BTreeMap::new(),
            search: None,
            view: None,
            side: None,
            browser: None,
            create_channel: None,
            profile: None,
            full_profile: None,
            group: None,
            dialog: None,
            details: None,
            ..self.clone()
        }
    }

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
