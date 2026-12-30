//! The commands the view sends to the sync thread.

use super::FlushTicket;
use crate::dialogs::view_data::Typed;
use crate::drafts_view::DraftsCommand;
use crate::interact::menu::{MenuKey, MenuQuery};
use crate::interact::{Choice, ControlId, Stamp};
use crate::media::{ClipKey, MediaKey};
use crate::record::RecordTarget;
use crate::richtext::Doc;
use crate::sync::{
    BookmarkCommand, ChannelAdminCommand, EmojiAddCommand, FilesCommand, PdfCommand,
    ScheduledCommand, ShareCommand, SnippetCommand, TextFilesCommand, ThreadsCommand, VipCommand,
    WindowCommand,
};
use crate::window;
use std::path::PathBuf;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    OpenChannel(String),
    /// A mention of a channel or a message link was clicked ([`crate::route_link`]). Opens
    /// `channel`, also one the sidebar lacks; with `ts`, jumps to that message as
    /// [`Command::JumpToMessage`]. A conversation Slack does not show you says so in a toast.
    OpenLinked {
        channel: String,
        ts: Option<String>,
        thread_ts: Option<String>,
    },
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
    /// in that thread, `broadcast` also posting it to the conversation. When the composer has
    /// pending files, they go with the text as one message once uploaded (no local row; the
    /// strip shows sending; `broadcast` is ignored, D3); a failure hands the text back through
    /// [`ViewState::composer_restores`] and keeps the files.
    Send {
        channel: String,
        thread_ts: Option<String>,
        text: String,
        broadcast: bool,
    },
    /// As [`Command::Send`] for a document (phase 8 D1): posted as `rich_text` blocks with a
    /// new `client_msg_id` and no text; the pending row shows its mrkdwn, its echo is matched
    /// by that id first, and [`Command::RetrySend`] sends the same blocks with the same id.
    /// With pending files it goes as their `initial_comment` (the mrkdwn); a failure hands the
    /// document back through [`ViewState::composer_restores`]. An empty document is ignored.
    SendDoc {
        conversation: String,
        thread: Option<String>,
        doc: Doc,
        broadcast: bool,
    },
    /// Replaces the text of message `ts` with `text` as typed.
    Edit {
        channel: String,
        ts: String,
        text: String,
    },
    /// Replaces message `ts` with `doc` as `rich_text` blocks (`chat.update`), its mrkdwn
    /// shown at once; a refusal puts the old version back. An edit starts from
    /// [`crate::MessageRow::edit_doc`].
    EditDoc {
        conversation: String,
        ts: String,
        doc: Doc,
    },
    /// The open edit of `ts` holds `doc` (`None`: nothing to keep), saved as a draft is.
    KeepEdit {
        channel: String,
        ts: String,
        /// It is open in the thread pane.
        in_thread: bool,
        doc: Option<Doc>,
    },
    /// Forgets the kept text of a refused form: the form that took it.
    DropRefusedForm(crate::FormKey),
    /// Forgets what was typed in a refused edit of message `ts` ([`ViewState::failed_edits`]).
    DropFailedEdit {
        channel: String,
        ts: String,
    },
    Delete {
        channel: String,
        ts: String,
    },
    /// `+:emoji:`: adds reaction `.2` to message `.1` of `.0`; yours stays, with no request.
    AddReaction(String, String, String),
    /// Cmd+Z in empty composer `.0`: rules in `take_back.rs`.
    TakeBack(String),
    /// Adds the signed-in user's reaction `name` to message `ts`, or removes it.
    ToggleReaction {
        channel: String,
        ts: String,
        name: String,
    },
    /// Loads the names [`crate::ReactionRow::who`] lacks for reaction `name` of message `ts`.
    NameReactors {
        channel: String,
        ts: String,
        name: String,
    },
    /// Hides the link preview `attachment_id` of your own message `ts` (D6): removed at once,
    /// then on Slack, only if it still is the same link. A refusal puts it back with a toast.
    HideUnfurl {
        channel: String,
        ts: String,
        attachment_id: i64,
    },
    /// Marks the conversation read up to its newest message, at once (Esc).
    MarkRead {
        channel: String,
    },
    /// The unread bar was clicked: scrolls to the first unread message.
    JumpToUnread {
        channel: String,
    },
    /// The first unread message came into view: the unread bar leaves.
    UnreadSeen {
        channel: String,
    },
    /// The messages of the open conversation on screen, asked for with
    /// [`crate::ConvView::rows_asked`] (its value is `ask`): none when something covers its list.
    RowsShown {
        ask: u64,
        shown: Vec<String>,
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
    /// The conversation in the user's sight, wherever its list stands: this workspace is
    /// shown, the window has the focus and nothing covers it. `None`: none.
    ConversationSeen(Option<String>),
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
    /// Gets a clip onto disk so it can play; [`ViewState::clip_load`] tracks it. Cancels the
    /// load before it, and frees the clip that was ready. One already on disk is ready without
    /// the network.
    LoadClip(ClipKey),
    /// The clip is not needed any more: cancels its load, or lets the cache drop its file, and
    /// clears [`ViewState::clip_load`]. Ignored for another clip than that one.
    CancelClip(ClipKey),
    /// Shows the open conversation's messages, or its files and links
    /// ([`crate::ConvView::channel_files`]). Opening a conversation (also the open one) and a jump
    /// to a message or day go back to the messages.
    SetChannelTab(crate::ChannelTab),
    /// The next rows of the "Files and links" tab.
    LoadMoreChannelFiles,
    /// Asks again for what the tab could not load.
    RetryChannelFiles,
    /// Downloading and opening files.
    Files(FilesCommand),
    /// The text of composer `key` ([`composer_key`]) changed: saved as its draft 400 ms
    /// after the last change; blank text deletes it.
    SaveDraft {
        key: String,
        text: String,
    },
    /// The window of this workspace that is in front, if any: only what it shows is marked read
    /// and does not notify. Send it before that window's reports.
    WindowFocus(Option<crate::Win>),
    /// The composer of `channel` (thread `thread_ts`) was edited: a `typing` frame, at most
    /// one per 3 s per conversation or thread, only while connected. Snap runs are demo only,
    /// so their frames go to the demo's recording sender, never to Slack.
    Typing {
        channel: String,
        thread_ts: Option<String>,
    },
    /// Signs out of this workspace locally; Slack is never called. Rules: `sync/ctx.rs`.
    SignOut,
    /// Searches for `query` as typed, showing `tab` at page `page`. Rules: `search_state.rs`.
    Search {
        query: String,
        tab: crate::SearchTab,
        page: u32,
    },
    /// Changes the open search from its page: the query or the order. Not kept among the
    /// recent searches. A blank query keeps a blank search open that asks nothing.
    RefineSearch {
        query: String,
        sort: crate::SearchSort,
    },
    /// Shows `tab` of the open search, or retries its failed first page. The query is not kept.
    SearchTab {
        tab: crate::SearchTab,
    },
    /// The Channels tab of the open search lists only the channels you are in, or all.
    SearchOnlyMine(bool),
    /// The From picker's people for `text`, and the In picker's direct message people, in
    /// [`crate::SearchView::people_options`].
    SearchPeopleOptions {
        text: String,
    },
    /// Closes the search; an answer still on its way is dropped.
    CloseSearch,
    /// Opens `channel` (also one the sidebar lacks) on 25 messages at or before `ts` and 25 after
    /// it, and sets [`crate::ConvView::highlight`]. A reply (`thread_ts` set, not `ts`) centres on
    /// its parent and opens the thread, the reply in [`crate::ConvView::thread_highlight`]. Not
    /// cached; while [`crate::ConvView::has_newer`], live messages wait, `ViewedLatest` marks none.
    JumpToMessage {
        channel: String,
        ts: String,
        thread_ts: Option<String>,
    },
    /// Shows `channel` from the day of `target`. Rules: `sync/history.rs`.
    JumpToDate {
        channel: String,
        target: crate::JumpTarget,
        now: chrono::DateTime<chrono::Utc>,
        tz: chrono_tz::Tz,
    },
    /// The list of the open `channel` reached its end while [`crate::ConvView::has_newer`]: loads
    /// the next newer page, one at a time.
    LoadNewer {
        channel: String,
    },
    /// The tint of `pane` ended its fade: clears that pane's highlight
    /// ([`crate::ConvView::highlight`] or [`crate::ConvView::thread_highlight`]), the other stays.
    HighlightSeen {
        pane: window::HighlightPane,
    },
    /// Makes section `name` (D1), before Channels; `emoji` is empty for none. `channels` move
    /// into it once Slack gave the section's id. Ignored in fallback mode, as are the other
    /// section writes below.
    CreateSection {
        name: String,
        emoji: String,
        channels: Vec<String>,
    },
    /// Sets the name and emoji of custom section `id`: an empty `emoji` takes it away.
    RenameSection {
        id: String,
        name: String,
        emoji: String,
    },
    /// Deletes custom section `id`; its conversations return to Channels or Direct messages.
    DeleteSection {
        id: String,
    },
    /// Moves conversations into section `section`, out of the ones they show in.
    MoveToSection {
        channels: Vec<String>,
        section: String,
    },
    /// Takes conversations out of their sections and Starred, back to their own lists.
    MoveHome {
        channels: Vec<String>,
    },
    /// Moves conversations into Starred, or out of it as [`Command::MoveHome`] (D5).
    SetStarred {
        channels: Vec<String>,
        starred: bool,
    },
    /// Puts a section beside `anchor`, both ids as shown. Kept on this computer; works in
    /// fallback mode, as the next one.
    MoveSection {
        section: String,
        anchor: String,
        side: crate::arrange::Side,
    },
    /// Sorts one section; `None` follows the sidebar. Kept on this computer.
    SetSectionSort {
        section: String,
        sort: Option<crate::view_sidebar::Sort>,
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
    /// How labels are written. A core is given it at its start; this changes it.
    SetDisplay(crate::Display),
    /// Changes what viewing a conversation does, also while signed out.
    SetChoices(crate::Choices),
    /// Filters the whole sidebar; kept on this computer.
    SetSidebarShow {
        show: crate::view_sidebar::Show,
    },
    /// Filters one section; `None` follows the sidebar. Kept on this computer.
    SetSectionShow {
        section: String,
        show: Option<crate::view_sidebar::Show>,
    },
    /// Hides or shows muted conversations; kept on this computer.
    SetHideMuted {
        hide: bool,
    },
    /// "VIP unreads" and the VIP list.
    Vip(VipCommand),
    /// Changes a filter of the DMs or Activity list or of Unreads; kept on this computer.
    SetSideChoice(crate::SideChoice),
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
    /// [`Command::MarkAllRead`] for what Unreads shows under a filter and sections, every
    /// match.
    MarkShownRead(crate::UnreadScope),
    /// Unreads: limits the view to section `Some` as well, or drops it from the choice;
    /// `None` shows every section. Kept in this workspace's cache.
    ChooseUnreadSection(Option<String>),
    /// While its toast shows: puts back the read state [`Command::MarkAllRead`] changed where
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
    /// Activity view: loads the shown filter's next page, while [`crate::ActivityList::has_more`].
    LoadMoreActivity,
    /// Activity: marks item `key` read or unread at once; a failure puts it back with a toast.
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
    /// Marks a saved message complete: it moves from Later's In progress tab to Completed. The
    /// toast offers [`Command::UncompleteSaved`], which moves it back.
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
    /// Your status, or away and active.
    Availability(super::Availability),
    /// Opens the profile popover of `user_id`. Rules: `sync/profile.rs`.
    OpenProfile {
        user_id: String,
    },
    CloseProfile,
    /// Opens the full profile of `user_id` ([`ViewState::full_profile`]), closing the popover
    /// and the details; again for the same person it tries a failed load once more. Rules:
    /// `sync/profile_full.rs`.
    OpenFullProfile {
        user_id: String,
    },
    CloseFullProfile,
    /// Saves your own profile's changed fields; ignored while a save runs.
    SaveProfile(crate::ProfileEdit),
    /// Opens the dialog of user group `id` ([`ViewState::group`]). Rules: `sync/groups.rs`.
    OpenGroup {
        id: String,
    },
    CloseGroup,
    /// Looks up the next members of the open group.
    MoreGroupMembers,
    /// Pins message `ts` of `channel`, or unpins it when it is pinned there: the row and the
    /// list change at once, then Slack; a refusal puts it back with a toast. A toast says
    /// "Pinned to #channel" or "Unpinned from #channel" ("this conversation" in a DM). Only a
    /// loaded message of the open conversation can be toggled.
    TogglePin {
        channel: String,
        ts: String,
    },
    /// The pinned list popover opened: loads `channel`'s pins again, and from now on
    /// [`crate::ConvView::pins`] shows them while that channel is open.
    LoadPins {
        channel: String,
    },
    /// A channel's bookmarks.
    Bookmark(BookmarkCommand),
    /// A channel's settings.
    ChannelAdmin(ChannelAdminCommand),
    /// The People view's find text; known matches show at once, Slack's once typing rests.
    SetPeopleQuery {
        query: String,
    },
    SetPeopleTab(crate::PeopleTab),
    /// Opens the channel browser (D14) on `query`, or changes its query. The team's channels
    /// load once per run; [`ViewState::browser`] filters and sorts them here.
    BrowseChannels {
        query: String,
    },
    /// The browser's order, kind and "Hide my channels". `Archived` first loads those channels.
    BrowseSortBy(crate::BrowseSort),
    BrowseKindOf(crate::BrowseKind),
    BrowseHideMine(bool),
    /// The next pages of a list shown in part.
    BrowseMore,
    CloseBrowser,
    /// Joins `channel` and opens it, closing the browser; from the search results (no browser
    /// open) it only joins, and the row shows as joined. A refusal shows a toast.
    Join {
        channel: String,
    },
    /// Joins the [`crate::JoinBar`]'s channel in place, once. A refusal shows a toast.
    JoinShown {
        channel: String,
    },
    /// Leaves `channel` at once: its row goes and, when it was open, the next sidebar row (else
    /// the one before) opens. A refusal puts the row back with a toast.
    Leave {
        channel: String,
    },
    /// Closes DM or group DM `channel` at once, as [`Command::Leave`] does a channel. It stays
    /// unread, and comes back with a newer message or when it is opened. Ignored for a channel.
    CloseConversation {
        channel: String,
    },
    /// Opens the details of `conversation` on `tab` ([`ViewState::details`]): its facts and
    /// Slack's permissions load once per open, the people and apps with their tabs. Closes
    /// any other open details.
    OpenDetails {
        conversation: String,
        tab: crate::DetailsTab,
    },
    CloseDetails,
    /// Shows another tab of the open details; Members and Integrations load on their first
    /// show, and again after a failure.
    SetDetailsTab(crate::DetailsTab),
    /// Filters the open details' people by name, real name or handle (any case, trimmed).
    SetMemberQuery {
        query: String,
    },
    /// Sets the topic: shown at once, put back with a toast when Slack refuses.
    SetTopic {
        conversation: String,
        topic: String,
    },
    /// As [`Command::SetTopic`] for the description.
    SetPurpose {
        conversation: String,
        purpose: String,
    },
    /// Renames the channel: `name` is normalised ([`crate::normalize_rename_name`]) and checked
    /// here; a refusal is [`crate::DetailsView::error`]. The row changes once Slack accepts.
    Rename {
        conversation: String,
        name: String,
    },
    /// Adds `users` to the channel; they join the list once Slack accepts, a refusal is a toast.
    Invite {
        conversation: String,
        users: Vec<String>,
    },
    /// `people` are mentioned in `conversation`'s box: reads them from the cache, and the
    /// channel's member list when its count is known and at most 500 and the list is missing
    /// or older than 5 minutes.
    CheckMembers {
        conversation: String,
        people: Vec<String>,
    },
    /// The question's "Invite and send": [`ConvView::absent_invite`] carries `request` and how
    /// it went.
    InviteAbsent {
        conversation: String,
        users: Vec<String>,
        request: u64,
    },
    /// Removes `user` from the channel: gone from the list at once, back with a toast when
    /// Slack refuses. Never yourself (use [`Command::Leave`]).
    Remove {
        conversation: String,
        user: String,
    },
    /// Archives the channel once Slack accepts; a refusal is a toast.
    Archive {
        conversation: String,
    },
    /// Sets a conversation's notification level (the bell): shown at once, written as its
    /// `desktop` pref with mobile following unless set otherwise; a refusal puts it back with
    /// a toast, a success reads the prefs again (D9).
    SetChannelLevel {
        channel: String,
        level: crate::Level,
    },
    /// Ends both kinds of mute, the lasting and the temporary one.
    Unmute {
        channel: String,
    },
    /// "Mute and hide": as [`Command::SetChannelLevel`] for the `muted` pref; an unmute also
    /// takes the conversation out of the legacy `muted_channels` list.
    SetMuted {
        channel: String,
        muted: bool,
    },
    /// "Temporarily mute"; the end is worked out when this is handled. `At(0)` ends it.
    TempMute {
        channel: String,
        mute: crate::TempMuteFor,
    },
    /// The global level (Preferences > Notifications).
    SetGlobalLevel(crate::Level),
    /// The keywords as typed in their field: comma separated.
    SetKeywords {
        text: String,
    },
    /// "Mute all sounds from Slack" (D12).
    SetMuteSounds(bool),
    /// Pauses notifications (a Pause row, or Custom's time): the end is worked out when this is
    /// handled, shown at once, `dnd.setSnooze` for the minutes rounded up; a refusal puts it
    /// back with a toast.
    Snooze {
        pause: crate::PauseFor,
    },
    /// "Resume notifications": ends the snooze as [`Command::Snooze`] starts one.
    EndSnooze,
    /// Saves the notification schedule (Preferences > Notifications) with `users.prefs.set`:
    /// shown at once, put back with a toast on a refusal, read again after a success.
    SetSchedule(crate::DndSchedule),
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
    /// The add people picker's matches for `query` in [`ViewState::add_people`]: people already
    /// in `conversation` are marked, `picked` ones left out, at most
    /// [`crate::ADD_PEOPLE_LIMIT`]. A blank query lists nobody.
    AddPeopleSearch {
        conversation: String,
        query: String,
        picked: Vec<String>,
    },
    /// Forwarding a message, or a file or link.
    Share(ShareCommand),
    /// Shows `text` as a toast with no action (the app's local notices, such as "Link copied").
    ShowToast {
        text: String,
    },
    /// The pointer or the focus came onto toast `seq` (`over`) or left it: its time stands
    /// still meanwhile.
    ToastOver {
        seq: u64,
        over: bool,
    },
    /// A screen reader is on or off: while on, a toast with an action stays longer.
    ReaderActive(bool),
    /// The button of toast `seq` was pressed: it goes.
    ToastUsed {
        seq: u64,
    },
    /// As [`Command::ShowToast`] with an "Open" action for the message box of `target`.
    ShowOpenToast {
        text: String,
        target: RecordTarget,
    },
    /// That action. The app carries it out: it may be in another workspace.
    OpenComposer(RecordTarget),
    /// Scheduling and the Scheduled list.
    Scheduled(ScheduledCommand),
    Drafts(DraftsCommand),
    Threads(ThreadsCommand),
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
    /// As [`Command::OpenDmAndSend`] with a document, sent as [`Command::SendDoc`]. The files of
    /// [`crate::NEW_MESSAGE_KEY`] move to the opened conversation and go with it, the document
    /// may then be empty. [`ViewState::new_message`] says how it ended.
    OpenDmAndSendDoc {
        users: Vec<String>,
        doc: Doc,
    },
    /// Adds files to composer `key` and starts their uploads. Rules: `sync/uploads.rs`.
    AttachFiles {
        key: String,
        paths: Vec<PathBuf>,
    },
    /// As [`Command::AttachFiles`] for pasted bytes of type `mime`; without a `name` it is
    /// "Pasted image <date and time>.<type>" (D4).
    AttachBytes {
        key: String,
        name: Option<String>,
        bytes: Vec<u8>,
        mime: String,
    },
    /// Drops every pending file of composer `key`, cancelling the uploads: the New message
    /// pane closed, or its draft was deleted. A file left on Slack by a refused share is
    /// deleted. Ignored while its Send waits for the conversation to open, or a recording is
    /// being posted from it.
    DiscardPending {
        key: String,
    },
    /// A command from the New message pane opened conversation `to` and the pane closed: files
    /// added meanwhile move to its composer, unsent. Rules: `sync/new_message.rs`.
    LeaveNewMessage {
        to: String,
    },
    /// The New message pane an earlier run left ([`super::ViewState::new_message_kept`]) holds
    /// this now: kept for the next start. Both empty: nothing is.
    KeepNewMessage {
        users: Vec<String>,
        doc: Doc,
    },
    /// Drops a pending GIF or file, cancelling its upload. Ignored while its message is being posted.
    RemovePending {
        key: String,
        local_id: u64,
    },
    /// Uploads a failed pending file again.
    RetryPending {
        key: String,
        local_id: u64,
    },
    /// Sends recording `id` as one message. Rules: `sync/recording.rs`.
    SendRecording {
        id: String,
        key: String,
        path: PathBuf,
        doc: Doc,
        broadcast: bool,
    },
    /// The user discarded recording `id` after a failed send: forgets what is kept for a retry.
    /// Ignored while a send of it runs.
    DiscardRecording {
        id: String,
    },
    Snippet(SnippetCommand),
    EmojiAdd(EmojiAddCommand),
    TextFiles(TextFilesCommand),
    Pdf(PdfCommand),
    Window(WindowCommand),
    /// The GIF picker's results for `query` once typing rests, the featured GIFs when it is
    /// blank: [`ViewState::gifs`].
    SearchGifs {
        query: String,
    },
    /// The GIF picker closed: a search that has not answered is dropped.
    StopGifSearch,
    /// Adds a GIF of the picker to composer `key` ([`composer_key`], not the New message
    /// pane's), sent with its next [`Command::Send`]; refused with a toast next to files.
    AttachGif {
        key: String,
        tile: crate::gifs::GifTile,
    },
    /// A composer's people search (`@` query, sent when [`crate::autocomplete::Autocomplete`]
    /// asks): edge `users/search` in `channel`. The answer, whose `composer` and `seq` are
    /// these, is [`ViewState::autocomplete_search`]; the people found are known to the core
    /// from then on. A failure answers `failed`.
    AutocompleteSearch {
        composer: String,
        seq: u64,
        query: String,
        channel: Option<String>,
    },
    /// Runs the slash command `doc` starts with. Rules: `sync/slash.rs`.
    RunSlash {
        conversation: String,
        thread: Option<String>,
        doc: Doc,
    },
    /// A New message pane command that needs no conversation ([`crate::PaneCommand::Run`]).
    RunPaneSlash(Doc),
    /// `(seq, yes)` to a command's question ([`crate::SlashOpen::asks`]). No gives it back.
    SlashAnswer(u64, bool),
    /// Removes ephemeral row `id` ([`crate::EphemeralRow::id`]).
    DismissEphemeral(u64),
    /// Presses the button of ephemeral row `id` that carries this [`crate::ControlPress`], as it
    /// was at `rev` ([`crate::EphemeralRow::rev`]); a press of an older picture is ignored. The
    /// app answers by changing or removing the row, or with a message.
    PressEphemeral {
        id: u64,
        rev: u64,
        button: usize,
    },
    /// Uses a control of a dialog or of an app's message. Rules: `sync/interact.rs`.
    UseControl {
        id: ControlId,
        stamp: Stamp,
        choice: Choice,
    },
    /// Opens or searches the menu of control `id`. Rules: `sync/options.rs`.
    SearchControlOptions {
        id: ControlId,
        query: MenuQuery,
    },
    /// Toggles a pick of the open multi menu. Rules: `sync/options.rs`.
    ToggleControlOption {
        id: ControlId,
        key: MenuKey,
    },
    /// Closes the open menu, sending its picks with `send`. Rules: `sync/options.rs`.
    CloseControlMenu {
        send: bool,
        confirmed: bool,
    },
    /// The text of a field of the open dialog. Rules: `sync/dialogs.rs`.
    SetDialogText {
        id: ControlId,
        text: Typed,
        /// Higher with each one: [`crate::dialogs::view_data::TextField::taken`] gives it back.
        count: u64,
    },
    /// Enter was pressed in a field with `enter_sends`: its text goes to the app, once.
    EnterDialogText {
        id: ControlId,
    },
    /// Submits the dialog with this `key`. Rules: `sync/dialogs.rs`.
    SubmitDialog {
        key: u64,
    },
    /// Cancel, Esc or the x of the dialog with this `key`. Rules: `sync/dialogs.rs`.
    CloseDialog {
        key: u64,
        all: bool,
    },
    /// [`Core::flush_drafts`]: saves drafts, drops the strips' refused-share files, acks.
    #[doc(hidden)]
    FlushDrafts(FlushTicket),
    #[cfg(feature = "test-support")]
    Idle(crate::idle::IdleTicket),
    Notices(crate::NoticeCommand),
    /// Demo only: the next simulated event at once, live or not (tests and scene snaps).
    #[cfg(feature = "test-support")]
    DemoTick,
    /// Demo only: the link drops while this many messages reach the open conversation.
    #[cfg(feature = "test-support")]
    DemoMiss(usize),
}
