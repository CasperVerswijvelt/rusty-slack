//! The commands the view sends to the sync thread.

use super::FlushTicket;
use crate::dialogs::view_data::Typed;
use crate::interact::menu::{MenuKey, MenuQuery};
use crate::interact::{Choice, ControlId, Stamp};
use crate::media::{ClipKey, MediaKey};
use crate::record::RecordTarget;
use crate::richtext::Doc;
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
    /// Forgets what was typed in a refused edit of message `ts` ([`ViewState::failed_edits`]).
    DropFailedEdit {
        channel: String,
        ts: String,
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
    /// [`ViewState::rows_asked`] (its value is `ask`): none when something covers its list.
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
    /// Saves file `file_id` of loaded message `ts` to the downloads folder;
    /// [`ViewState::downloads`] tracks it. Sent again after `Done`, it saves another copy
    /// (`name (1)`): the app disables the button once done.
    Download {
        channel: String,
        ts: String,
        file_id: String,
    },
    /// Opens the file saved for `file_id` with the system's app, or shows it in the file
    /// manager when `reveal`. Only a file this app saved in the downloads folder is opened;
    /// one gone from disk leaves [`ViewState::downloads`] (the card offers Download again).
    OpenDownload {
        file_id: String,
        reveal: bool,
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
    /// Searches for `query` as typed (modifiers such as `from:@name` included; Channels and
    /// People use its plain words only). Page 1 of another query starts every tab over, shows
    /// `tab` and loads only that one; so does page 1 of the open tab again, except that after
    /// a failed first page it retries that page alone. Page 1 of another tab of the same query
    /// shows that tab, which loads the first time only. A later page appends to `tab`, and
    /// only follows its last loaded one while [`crate::TabState::has_more`]. A blank query does
    /// nothing.
    Search {
        query: String,
        tab: crate::SearchTab,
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
    /// The day chip's "Jump to" menu: shows `channel` from the first message at or after the
    /// start of `target`'s local day (`now` and `tz` say which day that is), no highlight. With
    /// none, the latest messages; [`JumpTarget::Beginning`] the oldest. Sets
    /// [`ViewState::day_scroll`] to the row the list scrolls to, once. A load that fails shows
    /// the error and leaves the rows.
    JumpToDate {
        channel: String,
        target: crate::JumpTarget,
        now: chrono::DateTime<chrono::Utc>,
        tz: chrono_tz::Tz,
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
    /// How labels are written. A core is given it at its start; this changes it.
    SetDisplay(crate::Display),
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
    /// Changes a filter of the DMs or Activity list; kept on this computer.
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
    /// Sets your status (D8), at once, then on Slack; a refusal puts the old one back with a
    /// toast. `emoji` is a name with or without colons (`calendar`); text without an emoji gets
    /// `:speech_balloon:`, text is cut to 100 characters, empty text and emoji clear the status.
    /// `clear` is counted from now in your zone ([`crate::status::expiration`]).
    SetStatus {
        text: String,
        emoji: String,
        clear: crate::status::ClearAfter,
    },
    /// Clears your status: sends empty text, emoji and expiration.
    ClearStatus,
    /// Opens the profile popover of `user_id` ([`ViewState::profile`]). A user the cache lacks,
    /// or lacks the profile fields for, and that was not fetched this run, is fetched once with
    /// `users.info`. Its Message button sends [`Command::OpenDm`], which closes the popover.
    OpenProfile {
        user_id: String,
    },
    CloseProfile,
    /// Pins message `ts` of `channel`, or unpins it when it is pinned there: the row and the
    /// list change at once, then Slack; a refusal puts it back with a toast. A toast says
    /// "Pinned to #channel" or "Unpinned from #channel" ("this conversation" in a DM). Only a
    /// loaded message of the open conversation can be toggled.
    TogglePin {
        channel: String,
        ts: String,
    },
    /// The pinned list popover opened: loads `channel`'s pins again, and from now on
    /// [`ViewState::pins`] shows them while that channel is open.
    LoadPins {
        channel: String,
    },
    /// Adds a link bookmark to `channel`, at once, then on Slack; a refusal removes it with a
    /// toast. Only http and https links are accepted, a blank `title` is the link's host.
    /// [`ViewState::bookmark_add`] answers each call: an error for the form, else the form
    /// closes.
    AddBookmark {
        channel: String,
        link: String,
        title: Option<String>,
    },
    /// Downloads file `id` of the loaded Files view or of the open search's files, as
    /// [`Command::Download`].
    DownloadViewFile {
        id: String,
    },
    /// Opens the channel browser (D14) on `query`, or changes its query. The team's public
    /// channels load once per run; [`ViewState::browser`] filters them here.
    BrowseChannels {
        query: String,
    },
    CloseBrowser,
    /// Joins `channel` and opens it, closing the browser; from the search results (no browser
    /// open) it only joins, and the row shows as joined. A refusal shows a toast.
    Join {
        channel: String,
    },
    /// Joins the channel the join bar names ([`crate::JoinBar`]) where it is: nothing reopens
    /// or reloads. Ignored while that join runs. A refusal shows a toast.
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
    /// Sets the topic: shown at once (header and details), put back with a toast when Slack
    /// refuses.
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
    /// Forwards message `ts` of `channel` to conversation `to` with `note` (empty for none).
    /// A toast says how it went; its "View" action opens `to`. Where Slack has no forward the
    /// note and the message's link are posted instead (D16).
    ForwardMessage {
        channel: String,
        ts: String,
        to: String,
        note: String,
    },
    /// Shows `text` as a toast with no action (the app's local notices, such as "Link copied").
    ShowToast {
        text: String,
    },
    /// As [`Command::ShowToast`] with an "Open" action for the message box of `target`.
    ShowOpenToast {
        text: String,
        target: RecordTarget,
    },
    /// That action. The app carries it out: it may be in another workspace.
    OpenComposer(RecordTarget),
    /// The forward modal's destinations for `text`, in [`ViewState::forward_targets`]: the
    /// switcher's matcher and order. An empty text lists the recents.
    ForwardQuery {
        text: String,
    },
    /// The forward modal opened: the query starts over, so the recents show, not the last
    /// query's matches.
    OpenForward,
    /// Schedules `text` as typed for `post_at` (unix seconds; 5 minutes to 120 days ahead, D22)
    /// in `channel` or its thread. Nothing changes until Slack accepts it: then the composer's
    /// draft goes, [`ViewState::composer_cleared`] tells the app to clear it, and a toast says
    /// "Message scheduled for ..." with a "See all" action opening [`ViewKind::Scheduled`]. A
    /// refusal keeps the text and shows a toast with the reason.
    Schedule {
        channel: String,
        thread_ts: Option<String>,
        text: String,
        post_at: i64,
    },
    /// As [`Command::Schedule`] for a document: scheduled as `rich_text` blocks. The
    /// [`ViewState::composer_cleared`] signal carries the document.
    ScheduleDoc {
        conversation: String,
        thread: Option<String>,
        doc: Doc,
        post_at: i64,
    },
    /// Loads the scheduled messages (every page). Also sent by opening [`ViewKind::Scheduled`].
    LoadScheduled,
    /// Deletes scheduled message `id` of `channel`.
    DeleteScheduled {
        channel: String,
        id: String,
    },
    /// Deletes scheduled message `id`, then posts its text now. A failed post puts the text
    /// into that conversation's composer ([`ViewState::composer_restores`]) with a toast.
    SendScheduledNow {
        channel: String,
        id: String,
    },
    /// Moves scheduled message `id` to `post_at`: the new one is scheduled first, the old one
    /// deleted after, so a failure never loses the message.
    Reschedule {
        channel: String,
        id: String,
        post_at: i64,
    },
    /// Replaces scheduled message `id` with `doc` at the same time, in the same conversation
    /// and thread: the new one is scheduled first, the old one deleted after, so a failure never
    /// loses the message (a failed delete leaves both). An edit starts from
    /// [`crate::ScheduledRow::edit_doc`]. A blank `doc` does nothing.
    EditScheduled {
        id: String,
        doc: Doc,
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
    /// As [`Command::OpenDmAndSend`] with a document, sent as [`Command::SendDoc`]. The files of
    /// [`crate::NEW_MESSAGE_KEY`] move to the opened conversation and go with it, the document
    /// may then be empty. [`ViewState::new_message`] says how it ended.
    OpenDmAndSendDoc {
        users: Vec<String>,
        doc: Doc,
    },
    /// Adds files to composer `key` ([`composer_key`]) and starts their uploads (D1, D2). Over
    /// 10 files in the composer, a file over 1 GB, an empty or unreadable one: nothing is
    /// added and a toast says why (D4). The files are read from `paths`, never copied.
    /// [`ViewState::pending_files`] shows them; a [`Command::Send`] of that composer posts
    /// them with its text as one message, once every upload is done.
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
    /// pane closed. Ignored while its Send waits for the conversation to open.
    DiscardPending {
        key: String,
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
    /// Sends recording `id` (its media file is `path`) with `doc` and the pending files of
    /// composer `key` ([`composer_key`]) as one message; `doc` may be empty, a leading `/` is
    /// text. Nothing of it uploads before this, and [`ViewState::pending_files`] never lists it.
    /// `broadcast` also posts a reply to the conversation. Every one ends in one
    /// [`ViewState::recordings_sent`] for `id`, refusals included, which carries the text back
    /// on a failure; only sent again while it still runs, it adds none. The file is only read.
    /// Retry is this command again: it reuses what was uploaded, and after an unclear failure
    /// it first looks for the message.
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
    /// Runs the slash command `doc` starts with (see [`crate::is_slash_command`]) in a
    /// conversation or its thread: built-ins locally, the rest through Slack. The reply or
    /// error shows as [`ViewState::ephemerals`]; the conversation's earlier command feedback
    /// goes. A document that is no command is ignored. `/status` without text bumps
    /// [`ViewState::open_status_seq`].
    RunSlash {
        conversation: String,
        thread: Option<String>,
        doc: Doc,
    },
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
    /// Uses a control. One of a dialog ([`ViewState::dialog`]) keeps its `choice` for the submit;
    /// it goes to the app at once only when the app asked for that, and a failure then leaves the
    /// choice and shows a toast.
    ///
    /// One of an app's message in the channel list or the thread pane: `choice` goes to
    /// the app, once. `id` and `stamp` are of the [`crate::interact::control::Control`] it was
    /// made on, and its `confirm` is asked before this is sent. Nothing happens while another use
    /// of the message is on its way, when the control changed since, or when it has this choice
    /// already. A failure puts the earlier choice back and shows a toast.
    UseControl {
        id: ControlId,
        stamp: Stamp,
        choice: Choice,
    },
    /// Opens the menu of control `id` ([`ViewState::control_menu`]) and lists what fits `query`,
    /// empty at first; sent again at each change of its search field. One menu is open at a
    /// time. Works for every [`crate::interact::control::Kind::Menu`], its own options included.
    /// The same query again does nothing, but after a failure it asks again.
    SearchControlOptions {
        id: ControlId,
        query: MenuQuery,
    },
    /// Adds a row to the picks of the open multi menu `id`, or takes it away. Nothing is sent:
    /// [`Command::CloseControlMenu`] sends the picks. A menu of one sends its row's `choice` at
    /// once, with [`Command::UseControl`].
    ToggleControlOption {
        id: ControlId,
        key: MenuKey,
    },
    /// Closes the open menu. With `send`, the picks of a multi menu go to the app as a
    /// [`Command::UseControl`] would, when they differ from what the control has; else they are
    /// dropped. A control with a confirm is only sent with `confirmed`: the user said yes to it.
    /// A [`Command::UseControl`] of a menu of one may still follow.
    CloseControlMenu {
        send: bool,
        confirmed: bool,
    },
    /// The text of field `id` ([`crate::dialogs::view_data::TextField`]) of the open dialog, at
    /// each change. An optional field is emptied with an empty text.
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
    /// Submits the dialog with this [`crate::dialogs::view_data::DialogView::key`]. Refused with
    /// errors at the fields when they do not fit. Nothing happens when another one is on top.
    SubmitDialog {
        key: u64,
    },
    /// Closes the dialog with this `key` (Cancel, Esc), or with `all` every one below it that it
    /// belongs to as well (the x). What is typed in it is lost. Nothing happens when another one
    /// is on top.
    CloseDialog {
        key: u64,
        all: bool,
    },
    /// Sent by [`Core::flush_drafts`]: writes pending drafts, deletes the refused-share files
    /// left in the strips (once each), then acknowledges the ticket.
    /// Only the core can make a ticket.
    #[doc(hidden)]
    FlushDrafts(FlushTicket),
    /// Demo only: emits the next simulated event at once, live or not (tests and scene snaps).
    /// Other sources ignore it.
    #[cfg(feature = "test-support")]
    DemoTick,
    /// Demo only: the link drops, this many messages of others reach the open conversation
    /// meanwhile, and it is back.
    #[cfg(feature = "test-support")]
    DemoMiss(usize),
}
