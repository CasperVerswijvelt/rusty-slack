//! What the UI keeps for each signed-in workspace.

use super::edit_flow::Return;
use super::richtext_words::Opened;
use super::*;
use slack_core::KeptEdit;

/// One signed-in workspace: its `Core` and everything the UI keeps for it.
pub(crate) struct Workspace {
    pub(super) core: Core,
    pub(super) ui: WsUi,
}

impl Deref for Workspace {
    type Target = WsUi;
    fn deref(&self) -> &WsUi {
        &self.ui
    }
}

impl DerefMut for Workspace {
    fn deref_mut(&mut self) -> &mut WsUi {
        &mut self.ui
    }
}

/// The UI state of one workspace. [`State`] derefs to the active one (or an empty one while there
/// is none), so code about "the open conversation" reads `self.view`, `self.composers` and so on.
pub struct WsUi {
    /// The last view published by the workspace's core: rows borrow from it while the UI draws.
    pub(super) view: Arc<ViewState>,
    /// A test changed `view`: `settle` leaves it until the next refresh.
    #[cfg(feature = "test-support")]
    pub(super) faked: bool,
    /// [`Core::wakes`] when `view` was taken.
    #[cfg(feature = "test-support")]
    pub(super) taken_wakes: u64,
    /// Composer text per conversation id: app UI state, kept while the app runs.
    pub(super) composers: HashMap<String, TextEdit>,
    /// The message being edited in place (D16).
    pub(super) editing: Option<Editing>,
    /// Boxes left with changed text, by conversation, pane and message.
    pub(super) parked_edits: HashMap<(String, Pane, String), Editing>,
    /// The edits an earlier run left whose box has not opened yet, each with whether it opens
    /// with its row, or only when its edit is started. `None`: core's not taken yet.
    pub(super) restored_edits: Option<Vec<(KeptEdit, bool)>>,
    /// The pane each saved edit came from, by ts: a refused one reopens there.
    pub(super) saved_edit_panes: HashMap<String, Pane>,
    /// The `seq` of the newest refused edit taken (`ViewState::failed_edits`).
    pub(super) failed_edit_seen: u64,
    /// The `seq` of the newest recording send taken (`ViewState::recordings_sent`).
    pub(super) recording_seen: u64,
    /// An edit box just got the focus unasked (a refused edit reopened, a dialog closed): its row
    /// is to be brought into view.
    pub(super) edit_reveal: Option<(Pane, String)>,
    /// The row whose edit box just closed: it eases its height back (the open one always does).
    pub(super) edit_glide: Option<String>,
    /// The message with keyboard focus: `(pane, composer id of the pane's conversation, ts)`.
    /// See [`State::focused_message`].
    pub(super) msg_focus: Option<(Pane, String, String)>,
    /// The conversation and ts of the channel message focused last: where F6 goes back to.
    pub(super) last_message: Option<(String, String)>,
    /// The pane and channel of a join or unarchive that took the focus from its button.
    pub(super) bar_wait: Option<(Pane, String)>,
    /// The pane and channel of a bar asked to take the focus, and the count of asks.
    pub(super) bar_ask: Option<(Pane, String)>,
    pub(super) bar_asks: u64,
    /// The last message row the pointer entered: only it builds its hover toolbar, which the
    /// row's hover group shows and hides (`message_actions::toolbar`).
    pub(super) hover_msg: Option<(Pane, String)>,
    /// The row hovered before `hover_msg`: its toolbar stays built to fade out.
    pub(super) hover_prev: Option<(Pane, String)>,
    /// Where those two rows and the message lists are on screen: what places a compact toolbar.
    pub(super) toolbar_room: message_actions::Room,
    /// The autocomplete lists, one per composer that had a trigger.
    pub(super) ac: HashMap<String, autocomplete::AcUi>,
    /// The composer the focus is inside of (its box, any control in it), kept by the box's
    /// focus-within change: a click on one of its controls moves the focus off the text field
    /// for a moment, but not out of the box.
    pub(super) composer_within: Option<Pane>,
    /// The edit box the focus is inside of, as `composer_within` for the composer.
    pub(super) edit_within: Option<super::format_strip::Field>,
    /// The emoji picker, while one is open.
    pub(super) picker: Option<emoji_picker::Picker>,
    /// The "Add emoji" dialog, while open.
    pub(super) emoji_add: Option<super::emoji_add::EmojiAddUi>,
    /// The reaction pill under the pointer, for its tooltip.
    pub(super) reaction_tip: Option<super::reaction_tip::Hovered>,
    /// The open popover menu (a message's More menu, later the row menus).
    pub(super) menu: Option<menu::Menu>,
    /// The open form modal: one text field, an optional toggle.
    pub(super) form: Option<form_modal::Form>,
    /// "Create a text snippet": the dialog and what is filled in per message box.
    pub(super) snippet: snippet_modal::SnippetUi,
    /// The image viewer, while open.
    pub(super) viewer: Option<slack_core::ImageViewer>,
    /// The message list the open viewer was opened from.
    pub(super) viewer_pane: Pane,
    /// The key of the list row the viewer was opened from; `None` from a message.
    pub(super) viewer_return: Option<String>,
    /// Previous and next in the open viewer, when it was opened from a list that has them.
    pub(super) steps: Option<Box<super::viewer::Steps>>,
    /// The page of the PDF the viewer shows.
    pub(super) pdf_page: super::viewer::PdfPage,
    /// The root of the thread it was opened in, for a video in the thread pane.
    pub(super) viewer_thread: Option<String>,
    /// The link dialog (Cmd+Shift+U), while open.
    pub(super) link_dialog: Option<link_dialog::LinkDialog>,
    /// Set while the open form is the create channel one.
    pub(super) creating: Option<channel_browser::CreateWatch>,
    /// The channel browser, while open.
    pub(super) browser: Option<channel_browser::BrowserUi>,
    /// The message the delete confirm asks about: `(list, channel, ts)`.
    pub(super) confirm_delete: Option<(Pane, String, String)>,
    /// The "Delete file" confirm that is open.
    pub(super) confirm_file: Option<super::file_delete::FileConfirm>,
    /// The section the delete-section confirm asks about.
    pub(super) confirm_section: Option<String>,
    /// The scheduled message the delete confirm asks about: `(channel, id)`.
    pub(super) confirm_scheduled: Option<(String, String)>,
    pub(super) drafts: super::draft_intent::DraftsUi,
    /// A use of an app's control that waits for the app's confirm.
    pub(super) confirm_use: Option<super::controls::PendingUse>,
    pub(super) confirm_broadcast: Option<super::broadcast_confirm::PendingSend>,
    pub(super) confirm_absent: Option<super::absent_confirm::PendingAbsent>,
    /// The number of the last invite it asked for.
    pub(super) absent_requests: u64,
    /// What a confirm is sending right now, and the questions answered for it.
    pub(super) answered: Option<super::absent_confirm::Answered>,
    /// The mark all read confirm is open: what gets the focus back.
    pub(super) confirm_mark_all: Option<(super::edit_flow::Return, slack_core::UnreadFilter)>,
    /// An app's date and time pickers.
    pub(super) app_picker: super::controls::Pickers,
    /// The menu of an app's control that searches or takes several picks, while open.
    pub(super) control_popover: Option<super::controls::Popover>,
    /// What the list under the focused field last said (`list_counts`).
    pub(super) list_count: slack_core::ListCount,
    pub(super) dm_told: super::dm_notice::Told,
    pub(super) long_paste: super::long_paste::LongPaste,
    #[cfg(feature = "test-support")]
    pub(super) list_said: Option<String>,
    /// An app's open dialog.
    pub(super) app_dialog: super::app_dialog::DialogUi,
    /// The scheduled message being edited in place.
    pub(super) scheduled_edit: Option<views::ScheduledEdit>,
    /// The thread pane: right of the channel, opens with the thread and closes with it.
    pub(super) thread_pane: PaneState,
    /// The rows whose saved toggle or fold is easing their height. Only they glide: rows that
    /// arrive or load land whole.
    pub(super) saved_glide: HashSet<String>,
    /// The messages in sight in the message list and in the thread's, top to bottom, as the lists
    /// last reported them.
    pub(super) shown_rows: Vec<String>,
    pub(super) shown_replies: Vec<String>,
    /// The last [`ViewState::rows_asked`] taken.
    pub(super) rows_asked: Option<u64>,
    /// Folds on the move and when each turned, `None` until it has mounted (`folds.rs`).
    pub(super) folding: HashMap<String, Option<f64>>,
    /// A pane opened over the covering thread and its close is on the way: the thread no longer
    /// covers, so the pane shows (and takes the focus) in this very frame.
    pub(super) thread_dismissed: bool,
    /// Whether the reply composer's field has the focus (reported by the field itself), or lost it
    /// to the thread's unmount.
    pub(super) thread_input_focus: bool,
    /// The frame in which the reply composer lost the focus.
    pub(super) thread_blurred: Option<u64>,
    /// `thread_full` changed and the thread has not unmounted since.
    pub(super) layout_swap: bool,
    /// What `thread_full` was when the layout last reported (`layout_swapped`).
    pub(super) layout_full: bool,
    /// The thread that just closed, drawn while the pane closes.
    pub(super) thread_closing: Option<ThreadView>,
    /// The profile that just closed, drawn while the pane closes.
    pub(super) profile_closing: Option<FullProfileView>,
    /// The "Also send" checkbox of the reply composer.
    pub(super) thread_broadcast: bool,
    /// Whether the message list shows its bottom, as the list last reported it.
    pub(super) at_bottom: Option<bool>,
    /// The same for each thread's reply list, by root (`State::thread_at_bottom`).
    pub(super) thread_bottoms: HashMap<String, bool>,
    /// What the open conversation was last told: `Some(ts)` for viewing the latest, `None` for
    /// away from it. Each is sent on a change only.
    pub(super) reported: Option<(String, Option<String>)>,
    /// The conversation core was last told is in sight.
    pub(super) seen_sent: Option<String>,
    /// The thread, and how far in it, last told as seen.
    pub(super) thread_seen_sent: Option<(String, String, String)>,
    /// The message list is within one screen of its top.
    pub(super) near_top: bool,
    /// Scroll reports of the channel list near its top, or away from it.
    pub(super) top_reports: u64,
    /// Set while an older page waits to be drawn: [`State::top_reports`] as it landed.
    pub(super) top_recheck: Option<u64>,
    /// How far the message list is from its end, as it last reported it.
    pub(super) list_from_end: f64,
    /// The oldest loaded ts an older page was last asked for: one request per page.
    pub(super) older_asked: Option<String>,
    /// Avatars and previews: key to decoded image. Per workspace, so keys of two teams never mix.
    pub(super) media: media::Media,
    /// The New message pane (Cmd+N), while open.
    pub(super) new_msg: Option<new_message::NewMessage>,
    /// A pane closed while its Send waited: it comes back if the Send fails.
    pub(super) new_msg_stash: Option<new_message::NewMessage>,
    /// Who wrote what [`WsUi::take_typed`] moved here.
    pub(super) typed_by: Option<String>,
    /// The `seq` of the last Send of that pane core ended (`ViewState::new_message`).
    pub(super) new_msg_seq: u64,
    /// The pane an earlier run's Send left was opened (`ViewState::new_message_kept`).
    pub(super) new_msg_restored: bool,
    /// The title bar search field and the paging of its results.
    pub(super) search: search::SearchUi,
    /// The jump to a message: its flash and the newer page asked.
    pub(super) flash: jump::Flash,
    /// The scroll after a day jump (the day chip's menu).
    pub(super) day_jump: day_jump::DayJump,
    /// What the shown view (Unreads, Threads) keeps: focus, folds and paging.
    pub(super) view_ui: views::ViewUi,
    /// The same for the side list (DMs, Activity; D21).
    pub(super) side_ui: views::ViewUi,
    /// The Files view's filters, search field and picker.
    pub(super) files_ui: views::FilesUi,
    pub(super) channel_ui: super::channel_files::ChannelUi,
    /// Attachments whose long text is expanded: `(message ts, attachment id)`.
    pub(super) shown_more: HashSet<(String, i64)>,
    /// Presses of "Show N more rows" per table block, by the block's key.
    pub(super) table_presses: HashMap<String, usize>,
    /// The blocks whose table is wider than its box, which the keyboard can scroll.
    pub(super) wide_tables: HashSet<String>,
    /// Which pictures are folded away (`media_fold.rs`).
    pub(super) folds: Folds,
    /// The picture under the pointer, which plays while animations are off.
    pub(super) hovered_picture: Option<MediaKey>,
    /// The pane a file drag hovers: its "Upload to" tint shows.
    pub(super) drop_hover: Option<Pane>,
    /// The `seq` of the newest composer restore applied (`ViewState::composer_restores`).
    pub(super) restored: u64,
    /// The set-status modal (Cmd+Shift+Y), while open.
    pub(super) status_modal: Option<status_modal::StatusModal>,
    /// The calendar of the status dialog's date field.
    pub(super) status_calendar: rune_kit::DatePickerState,
    /// The last `ViewState::open_status_seq` seen: a new value opens the status modal once.
    pub(super) status_seq: u64,
    /// The last `ViewState::gif_open` seen: a new one opens the GIF picker once.
    pub(super) gif_seq: u64,
    /// The last `ViewState::slash_open` seen: a new one opens its target once.
    pub(super) slash_seq: u64,
    /// The confirm a command asked: its `seq` and the conversation selected then. It ends
    /// with a yes or no to core (`slash_open.rs`).
    pub(super) slash_confirm: Option<(u64, Option<String>)>,
    /// The details form `/rename` or `/description` (true) asked for, of this conversation,
    /// once the details are loaded.
    pub(super) slash_edit: Option<(String, bool)>,
    /// The custom date and time modal (schedule, Remind me), while open.
    pub(super) schedule_modal: Option<schedule_modal::ScheduleModal>,
    /// The `seq` of the last composer clear applied (`ViewState::composer_cleared`).
    pub(super) cleared: Option<u64>,
    /// The element the profile popover hangs from.
    pub(super) profile_anchor: Option<String>,
    /// Where that element sits, in window points, once laid out.
    pub(super) profile_anchor_rect: Option<[f32; 4]>,
    /// The forward modal, while open.
    pub(super) forward: Option<forward::Forward>,
    /// The channel whose pinned list popover is open.
    pub(super) pins_open: Option<String>,
    /// The clock when the channel browser or the pinned list last opened: its list fades from
    /// loading to content only once that surface has finished appearing.
    pub(super) list_opened: f64,
    /// The details modal's leave or archive confirm, while one is asked.
    pub(super) details_confirm: Option<details::Confirm>,
    /// The conversation `details_confirm` was asked for: it ends when the details move on.
    pub(super) details_confirm_for: Option<String>,
    /// `details_confirm` was asked without the details, over the browser or a pane.
    pub(super) details_confirm_alone: Option<details::Alone>,
    /// The field the details were opened from.
    pub(super) details_back: Return,
    /// The full profile's edit form, while open or saving.
    pub(super) profile_edit: Option<profile::ProfileEditUi>,
    /// The form closed: "Edit profile" takes the focus as it comes back.
    pub(super) profile_edit_refocus: bool,
    /// The details were closed here and core still shows them.
    pub(super) details_closing: bool,
    /// Leave was chosen outside the details modal for this private channel: its confirm is asked
    /// once that channel's details show.
    pub(super) leave_pending: Option<String>,
    /// The rename form waits for core's answer: the title it was sent against.
    pub(super) rename_wait: Option<String>,
    /// The Members tab's search field.
    pub(super) member_search: TextEdit,
    /// The People view's find field and highlight.
    pub(super) people: super::views::PeopleUi,
    /// The Add people picker over the details, while open.
    pub(super) add_people: Option<add_people::AddPeople>,
    pub(super) bulk: Option<bulk_manage::BulkManage>,
    /// The add-bookmark form waits for core's answer: the `bookmark_add.seq` it was sent after.
    pub(super) bookmark_wait: Option<u64>,
    /// Measured chip widths of the bookmarks bar, for its "More" split.
    pub(super) bookmark_bar: bookmarks::Measured,
    /// Widths layout reported of the controls that are left out when they do not fit.
    pub(super) fit: fit::Fit,
}

impl WsUi {
    /// What was typed and core does not keep moves to the workspace that takes over: the New
    /// message pane and the snippets. A pane whose Send waits comes back from core. Who signed
    /// in is known later: [`State::drop_typed_by_another`].
    pub(super) fn take_typed(&mut self, old: &mut WsUi) {
        let panes = [
            (&mut self.new_msg, &mut old.new_msg),
            (&mut self.new_msg_stash, &mut old.new_msg_stash),
        ];
        for (to, from) in panes {
            *to = from.take().filter(|n| !n.sending());
            if let Some(n) = to {
                n.blur();
            }
        }
        self.snippet.take_drafts(&mut old.snippet);
        self.typed_by = old.typed_by.take().or_else(|| old.view.self_id.clone());
    }

    pub(super) fn new(cache: media::SharedCache) -> WsUi {
        WsUi {
            view: Arc::new(ViewState::default()),
            #[cfg(feature = "test-support")]
            faked: false,
            #[cfg(feature = "test-support")]
            taken_wakes: 0,
            composers: HashMap::new(),
            editing: None,
            parked_edits: HashMap::new(),
            restored_edits: None,
            saved_edit_panes: HashMap::new(),
            failed_edit_seen: 0,
            recording_seen: 0,
            edit_reveal: None,
            msg_focus: None,
            last_message: None,
            bar_wait: None,
            bar_ask: None,
            bar_asks: 0,
            hover_msg: None,
            hover_prev: None,
            toolbar_room: Default::default(),
            ac: HashMap::new(),
            composer_within: None,
            edit_within: None,
            picker: None,
            emoji_add: None,
            reaction_tip: None,
            menu: None,
            form: None,
            snippet: Default::default(),
            long_paste: Default::default(),
            viewer: None,
            viewer_pane: Pane::Channel,
            viewer_return: None,
            steps: None,
            pdf_page: Default::default(),
            viewer_thread: None,
            link_dialog: None,
            creating: None,
            browser: None,
            confirm_delete: None,
            confirm_file: None,
            confirm_section: None,
            confirm_scheduled: None,
            drafts: Default::default(),
            confirm_use: None,
            confirm_broadcast: None,
            confirm_absent: None,
            absent_requests: 0,
            answered: None,
            confirm_mark_all: None,
            app_picker: Default::default(),
            control_popover: None,
            list_count: Default::default(),
            dm_told: Default::default(),
            #[cfg(feature = "test-support")]
            list_said: None,
            app_dialog: Default::default(),
            scheduled_edit: None,
            // Closed until a thread opens. Dragging stops at the limits; the edge snaps to the
            // default (`thread_width_changed`).
            thread_pane: PaneState::new(theme::THREAD_W)
                .range(theme::THREAD_MIN_W, theme::THREAD_MAX_W)
                .auto_collapse(false)
                .collapsed(),
            saved_glide: HashSet::new(),
            shown_rows: Vec::new(),
            rows_asked: None,
            shown_replies: Vec::new(),
            folding: HashMap::new(),
            thread_dismissed: false,
            thread_input_focus: false,
            layout_full: false,
            thread_blurred: None,
            layout_swap: false,
            thread_closing: None,
            profile_closing: None,
            edit_glide: None,
            thread_broadcast: false,
            at_bottom: None,
            thread_bottoms: HashMap::new(),
            reported: None,
            seen_sent: None,
            thread_seen_sent: None,
            near_top: false,
            top_reports: 0,
            top_recheck: None,
            list_from_end: 0.0,
            older_asked: None,
            media: media::Media::new(cache),
            new_msg: None,
            new_msg_stash: None,
            typed_by: None,
            new_msg_seq: 0,
            new_msg_restored: false,
            search: search::SearchUi::new(),
            flash: jump::Flash::default(),
            day_jump: day_jump::DayJump::default(),
            view_ui: views::ViewUi::default(),
            side_ui: views::ViewUi::default(),
            files_ui: Default::default(),
            channel_ui: Default::default(),
            shown_more: HashSet::new(),
            table_presses: HashMap::new(),
            wide_tables: HashSet::new(),
            folds: Folds::default(),
            hovered_picture: None,
            drop_hover: None,
            restored: 0,
            status_modal: None,
            status_calendar: Default::default(),
            status_seq: 0,
            gif_seq: 0,
            slash_seq: 0,
            slash_confirm: None,
            slash_edit: None,
            schedule_modal: None,
            cleared: None,
            profile_anchor: None,
            profile_anchor_rect: None,
            forward: None,
            pins_open: None,
            list_opened: 0.0,
            details_confirm: None,
            details_confirm_for: None,
            details_confirm_alone: None,
            details_back: Return::Composer(Pane::Channel),
            profile_edit: None,
            profile_edit_refocus: false,
            details_closing: false,
            leave_pending: None,
            rename_wait: None,
            member_search: TextEdit::default(),
            people: Default::default(),
            add_people: None,
            bulk: None,
            bookmark_wait: None,
            bookmark_bar: bookmarks::Measured::default(),
            fit: fit::Fit::default(),
        }
    }
}

/// The inline edit field of one message.
pub(super) struct Editing {
    pub(super) channel: String,
    pub(super) pane: Pane,
    pub(super) ts: String,
    /// The text the box opened with, if Slack had confirmed it: left like that, Enter sends
    /// nothing.
    pub(super) untouched: Option<Doc>,
    /// The message's document as Slack sent it: code blocks get their border and language back.
    pub(super) source: Doc,
    pub(super) edit: TextEdit,
    /// What the field held on open, to see that a save loses nothing.
    pub(super) opened: Opened,
    /// While parked: whether the box comes back with its row, or only when its edit is
    /// started again.
    pub(super) reopen: bool,
    /// The text core was last told to keep over a quit.
    pub(super) kept: Option<Doc>,
}

impl Editing {
    /// Whether Rune dropped a pill: saving would send its words and lose the element.
    pub(super) fn lost_pill(&self) -> bool {
        self.opened.lost(&self.edit)
    }
}
