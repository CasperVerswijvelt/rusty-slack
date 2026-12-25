//! The UI state: types, construction and launch.

use super::edit_flow::Return;
use super::shortcuts;
use super::workspace_menu::WhichMenu;
use super::*;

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
    /// Composer text per conversation id: app UI state, kept while the app runs.
    pub(super) composers: HashMap<String, TextEdit>,
    /// The message being edited in place (D16).
    pub(super) editing: Option<Editing>,
    /// Boxes left with changed text, by conversation, pane and message. In memory only.
    pub(super) parked_edits: HashMap<(String, Pane, String), Editing>,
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
    /// The last message row the pointer entered: only it builds its hover toolbar, which the
    /// row's hover group shows and hides (`message_actions::toolbar`).
    pub(super) hover_msg: Option<(Pane, String)>,
    /// The row hovered before `hover_msg`: its toolbar stays built to fade out.
    pub(super) hover_prev: Option<(Pane, String)>,
    /// Where those two rows and the message lists are on screen: what places a compact toolbar.
    pub(super) toolbar_room: message_actions::Room,
    /// The channel list has room for any picture at its own size.
    pub(super) roomy_list: bool,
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
    pub(super) confirm_mark_all: Option<super::edit_flow::Return>,
    /// An app's date and time pickers.
    pub(super) app_picker: super::controls::Pickers,
    /// The menu of an app's control that searches or takes several picks, while open.
    pub(super) control_popover: Option<super::controls::Popover>,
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
    /// The message list is within one screen of its top.
    pub(super) near_top: bool,
    /// How far the message list is from its end, as it last reported it.
    pub(super) list_from_end: f64,
    /// The row count an older page was last asked for: one request per page.
    pub(super) older_asked: Option<usize>,
    /// Avatars and previews: key to decoded image. Per workspace, so keys of two teams never mix.
    pub(super) media: media::Media,
    /// The New message pane (Cmd+N), while open.
    pub(super) new_msg: Option<new_message::NewMessage>,
    /// A pane closed while its Send waited: it comes back if the Send fails.
    pub(super) new_msg_stash: Option<new_message::NewMessage>,
    /// The `seq` of the last Send of that pane core ended (`ViewState::new_message`).
    pub(super) new_msg_seq: u64,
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
    pub(super) fn new(cache: media::SharedCache) -> WsUi {
        WsUi {
            view: Arc::new(ViewState::default()),
            composers: HashMap::new(),
            editing: None,
            parked_edits: HashMap::new(),
            saved_edit_panes: HashMap::new(),
            failed_edit_seen: 0,
            recording_seen: 0,
            edit_reveal: None,
            msg_focus: None,
            hover_msg: None,
            hover_prev: None,
            toolbar_room: Default::default(),
            roomy_list: false,
            ac: HashMap::new(),
            composer_within: None,
            edit_within: None,
            picker: None,
            emoji_add: None,
            reaction_tip: None,
            menu: None,
            form: None,
            snippet: Default::default(),
            viewer: None,
            viewer_pane: Pane::Channel,
            viewer_return: None,
            pdf_page: Default::default(),
            viewer_thread: None,
            link_dialog: None,
            creating: None,
            browser: None,
            confirm_delete: None,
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
            near_top: false,
            list_from_end: 0.0,
            older_asked: None,
            media: media::Media::new(cache),
            new_msg: None,
            new_msg_stash: None,
            new_msg_seq: 0,
            search: search::SearchUi::new(),
            flash: jump::Flash::default(),
            day_jump: day_jump::DayJump::default(),
            view_ui: views::ViewUi::default(),
            side_ui: views::ViewUi::default(),
            files_ui: Default::default(),
            channel_ui: Default::default(),
            shown_more: HashSet::new(),
            folds: Folds::default(),
            hovered_picture: None,
            drop_hover: None,
            restored: 0,
            status_modal: None,
            status_calendar: Default::default(),
            status_seq: 0,
            gif_seq: 0,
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

pub struct State {
    /// Every signed-in workspace, in the rail's order; only `active` is drawn.
    pub(super) workspaces: Vec<Workspace>,
    pub(super) active: usize,
    /// Stands in for the active workspace while there is none (the sign-in screen).
    pub(super) idle: WsUi,
    /// The decoder cache all workspaces share.
    pub(super) image_cache: media::SharedCache,
    /// The demo: no account behind it, so nothing is added, saved or signed out for real.
    pub(super) demo: bool,
    /// Where downloads are saved, shared with every workspace's core.
    pub(super) downloads: DownloadFolder,
    pub(super) login: super::login::Login,
    /// The rail menu that is open: the active tile's or your avatar's.
    pub(super) rail_menu: Option<WhichMenu>,
    /// The list of shortcuts, while open.
    pub(super) shortcut_list: Option<shortcuts::ShortcutsUi>,
    /// The title bar's Recent list is open.
    pub(super) recent_open: bool,
    /// Words from a hidden workspace's view, toasted in the one on screen.
    pub(super) late_toasts: Vec<String>,
    /// The team the sign-out confirm asks about.
    pub(super) confirm_sign_out: Option<String>,
    /// The sidebar rows held in sight (`sidebar_hold.rs`); a workspace switch drops them.
    pub(super) hold: super::sidebar_hold::Hold,
    /// The drags of the sidebar and its moved section (`arrange_drag.rs`).
    pub(super) arrange: super::arrange_drag::Arrange,
    /// The same for the DMs and Activity lists (`views/side_hold.rs`).
    pub(super) side_hold: super::views::SideHold,
    /// What "Find a DM" filters by; it clears when the list closes.
    pub(super) dm_query: TextEdit,
    /// A side list's Unreads switch as just pressed, until core's answer lands: the knob
    /// moves with the press.
    pub(super) side_flip: Option<bool>,
    /// `None` in headless tests: nothing wakes the UI, the test refreshes by hand.
    pub(super) app: Option<AppHandle<State>>,
    pub(super) sidebar: PaneState,
    /// The sidebar, then the thread pane: resized by the user and not saved yet.
    pub(super) pane_moved: [bool; 2],
    /// The width the card (sidebar, message pane and thread pane) laid out at: the window's, so
    /// one for every workspace.
    pub(super) card_w: f32,
    /// The window as last laid out, in view points.
    pub(super) view_size: [f32; 2],
    pub(super) signin: Signin,
    /// A helper run from the main view failed or was cancelled: a banner says so until dismissed.
    pub(super) signin_failed: bool,
    /// What that banner says.
    pub(super) signin_failed_text: &'static str,
    /// Every command sent to `Core`, when a test asked for the record.
    pub(super) sent: Option<Vec<Command>>,
    /// The `LoadMedia` keys sent, in order, when a test asked for the record (the view builds
    /// from `&State`, so these cannot go through `command`).
    pub(super) media_sent: RefCell<Option<Vec<MediaKey>>>,
    /// The channel [`State::open_channel`] asked core for last, until core shows it: a core
    /// that has not read the command yet has not counted its loads.
    pub(super) open_requested: RefCell<Option<String>>,
    /// The last view's zoom and the device pixels per view point (screen scale times zoom):
    /// what a picture drawn at some points needs decoded (`State::image_sized`).
    pub(super) px_scale: Cell<[f32; 2]>,
    /// The read-position reports (`ViewedLatest`, `ScrolledAway`), kept apart so a test of
    /// something else is not bothered by the list's own reports.
    pub(super) sent_reads: Vec<Command>,
    /// The `Typing` frames, kept apart for the same reason: every edit sends one.
    pub(super) sent_typing: Vec<Command>,
    pub(super) sent_seen: Vec<Command>,
    /// The sidebar's holds as told, kept apart: the pointer alone sends them.
    pub(super) sent_held: Vec<bool>,
    /// The `WindowFocus` values sent per workspace team, when a test asked for the record.
    pub(super) focus_sent: RefCell<Option<Vec<(String, bool)>>>,
    /// The window is the active one. Rune reports changes; until it does, it counts as focused.
    pub(super) window_focused: bool,
    /// The window is closed and the app runs on (see `background`).
    pub(super) closed: bool,
    pub(super) background: super::tray::Background,
    /// Where the app icon badge goes: a no-op until the app installs the real one.
    pub(super) badge_sink: Arc<dyn crate::badge::BadgeSink>,
    /// The badge last sent to the sink.
    pub(super) badge_shown: Option<slack_core::DockBadge>,
    /// Where the tray icon goes, whether the shell is up for it, and what it shows now.
    pub(super) tray_sink: Arc<dyn crate::tray::TraySink>,
    pub(super) tray_ready: bool,
    /// Whether the app menu's "Settings…" is enabled, as `main` installs it.
    #[cfg(target_os = "macos")]
    pub(super) app_menu_enabled: bool,
    pub(super) tray_shown: Option<slack_core::TrayView>,
    /// Draft flushes, for tests.
    #[cfg(feature = "test-support")]
    pub(super) flushes: std::cell::Cell<u32>,
    /// The folder a quit removes instead of the demo's, which the tests of a process share.
    #[cfg(feature = "test-support")]
    pub demo_media: Option<std::path::PathBuf>,
    /// A hidden workspace is taking a view: it reports no read position.
    pub(super) taking_hidden: bool,
    /// The Cmd+, Preferences, while open.
    pub(super) prefs: Option<prefs::Prefs>,
    /// The Preferences section shown last in this run.
    pub(super) prefs_last: Option<prefs::Section>,
    /// Zoom and theme: defaults until `launch` loads the file.
    pub(super) settings: Settings,
    /// Where `settings` are saved; `None` in the demo, snaps and tests.
    pub(super) settings_dir: Option<PathBuf>,
    /// The `SaveDraft` commands sent, when a test asked for the record.
    pub(super) sent_drafts: Vec<Command>,
    /// Aa hid the formatting strip: for every composer, for the run.
    pub(super) strip_hidden: bool,
    /// Where `Core`'s notifications go: a no-op until the app installs the real one.
    pub(super) notifier: Arc<dyn Notifier>,
    pub(super) sound_player: Arc<dyn crate::sound::SoundPlayer>,
    /// The window title last set.
    pub(super) window_title: String,
    /// The time zone Remind me times are made in.
    pub(super) tz: chrono_tz::Tz,
    /// Today in `tz`, as chips word their days: it moves at local midnight (`day_jump.rs`).
    pub(super) today: chrono::NaiveDate,
    /// The one clip that plays, whichever workspace it is in (`clip_player.rs`).
    pub(super) clips: super::clip_player::Clips,
    /// Recordings being made or waiting to be sent (`recorder.rs`).
    pub(super) recordings: super::recorder::Recordings,
    /// The primary pointer cannot hover, as the last build of the window saw.
    pub(super) hoverless: std::cell::Cell<bool>,
    /// The daily release check: `None` in the demo, tests and with the check off.
    pub(super) updates: Option<UpdateChecker>,
    /// Demo only: draws as if Increase Contrast were on (snaps).
    pub(super) force_contrast: bool,
    /// A right-click on a message's text selects the word there: macOS only. Tests set it.
    pub right_click_picks_word: bool,
    /// The screen area the window minimum was last set for (None inside: unknown); None until the first sync.
    pub(super) min_screen: Option<Option<(f32, f32)>>,
}

impl Deref for State {
    type Target = WsUi;
    fn deref(&self) -> &WsUi {
        self.workspaces
            .get(self.active)
            .map_or(&self.idle, |w| &w.ui)
    }
}

impl DerefMut for State {
    fn deref_mut(&mut self) -> &mut WsUi {
        match self.workspaces.get_mut(self.active) {
            Some(w) => &mut w.ui,
            None => &mut self.idle,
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
    /// `[unsupported]` labels the field held on open (a message may say the word): more than that
    /// means Rune dropped a pill, and saving would send the label and lose the element.
    pub(super) strays: usize,
    /// While parked: whether the box comes back with its row, or only when its edit is
    /// started again.
    pub(super) reopen: bool,
}

impl State {
    /// Whether the long text of attachment `id` of message `ts` is expanded.
    pub(super) fn shows_more(&self, ts: &str, id: i64) -> bool {
        self.shown_more.contains(&(ts.to_string(), id))
    }

    /// "Show more" / "Show less" of an attachment's long text.
    pub(super) fn toggle_show_more(&mut self, ts: &str, id: i64, pane: Pane, tx: &mut Tx) {
        let k = (ts.to_string(), id);
        if !self.shown_more.remove(&k) {
            self.shown_more.insert(k);
        }
        self.glide_row(ts, pane, tx);
    }

    /// As `at_bottom`, for the shown thread's list (`None` until it reports: a fresh list sits
    /// at its bottom).
    pub(super) fn thread_at_bottom(&self) -> Option<bool> {
        let root = &self.thread_shown()?.root_ts;
        self.thread_bottoms.get(root).copied()
    }

    /// The row of message `ts` in `pane` changes its height in this commit, and eases it. Its
    /// top stays under the pointer (the rows below move), except in a list at its bottom, where
    /// the bottom stays: the row below holds, and with none the list's end does.
    pub(super) fn glide_row(&mut self, ts: &str, pane: Pane, tx: &mut Tx) {
        // Only this row glides, as a saved toggle's does.
        self.saved_glide = HashSet::from([ts.to_string()]);
        let (pinned, own) = match pane {
            Pane::Channel => (self.at_bottom != Some(false), ts.to_string()),
            Pane::Thread => (
                self.thread_at_bottom() != Some(false),
                super::thread::row_key(ts),
            ),
        };
        let keep = if pinned {
            match pane {
                Pane::Channel => {
                    let mut rows = self.view.messages.iter().skip_while(|m| m.ts != ts);
                    rows.nth(1).map(|m| m.ts.clone())
                }
                Pane::Thread => self.thread_shown().and_then(|th| {
                    let mut rows = th.rows.iter().skip_while(|m| m.ts != ts);
                    rows.nth(1).map(|m| super::thread::row_key(&m.ts))
                }),
            }
        } else {
            Some(own)
        };
        if let Some(keep) = keep {
            tx.keep_on_screen(keep);
        }
    }

    /// `source` is `None` when there is no session: the sign-in screen shows.
    pub fn new(app: Option<AppHandle<State>>, source: Option<Source>, tz: chrono_tz::Tz) -> State {
        State::with_downloads(app, source, tz, None)
    }

    /// As [`State::new`]; `downloads` is where the demo saves files (`None`: Download is
    /// disabled). A session uses the user's Downloads folder.
    pub fn with_downloads(
        app: Option<AppHandle<State>>,
        source: Option<Source>,
        tz: chrono_tz::Tz,
        downloads: Option<PathBuf>,
    ) -> State {
        let image_cache = media::SharedCache::default();
        let mut s = State {
            workspaces: Vec::new(),
            active: 0,
            idle: WsUi::new(image_cache.clone()),
            image_cache,
            demo: false,
            downloads: DownloadFolder::new(match &source {
                Some(Source::Demo { .. }) | None => downloads,
                Some(_) => downloads_dir(),
            }),
            login: Default::default(),
            rail_menu: None,
            shortcut_list: None,
            recent_open: false,
            late_toasts: Vec::new(),
            confirm_sign_out: None,
            hold: Default::default(),
            arrange: Default::default(),
            side_hold: Default::default(),
            dm_query: super::search::single_line(),
            side_flip: None,
            app,
            // Dragging stops at the minimum: a sidebar dragged shut had no way back.
            card_w: 0.0,
            view_size: [0.0; 2],
            pane_moved: [false; 2],
            sidebar: PaneState::new(theme::SIDEBAR_W)
                .range(theme::SIDEBAR_MIN_W, theme::SIDEBAR_MAX_W)
                .auto_collapse(false),
            signin: Signin::Idle,
            signin_failed: false,
            signin_failed_text: slack_auth::SIGNIN_FAILED_TEXT,
            sent: None,
            media_sent: RefCell::new(None),
            open_requested: RefCell::new(None),
            px_scale: Cell::new([1.0, 1.0]),
            sent_reads: Vec::new(),
            sent_typing: Vec::new(),
            sent_seen: Vec::new(),
            sent_held: Vec::new(),
            focus_sent: RefCell::new(None),
            window_focused: true,
            closed: false,
            background: Default::default(),
            badge_sink: Arc::new(crate::badge::NoopBadge),
            badge_shown: None,
            tray_sink: Arc::new(crate::tray::NoopTray),
            tray_ready: false,
            #[cfg(target_os = "macos")]
            app_menu_enabled: true,
            tray_shown: None,
            #[cfg(feature = "test-support")]
            flushes: std::cell::Cell::new(0),
            #[cfg(feature = "test-support")]
            demo_media: None,
            taking_hidden: false,
            prefs: None,
            prefs_last: None,
            settings: Settings::default(),
            settings_dir: None,
            sent_drafts: Vec::new(),
            strip_hidden: false,
            notifier: Arc::new(NoopNotifier),
            sound_player: Arc::new(crate::sound::SilentPlayer),
            window_title: String::new(),
            tz,
            today: slack_core::today_in(tz),
            clips: Default::default(),
            recordings: Default::default(),
            hoverless: Default::default(),
            updates: None,
            force_contrast: false,
            right_click_picks_word: cfg!(target_os = "macos"),
            min_screen: None,
        };
        if let Some(source) = source {
            s.start_core(source, tz);
        }
        s
    }

    /// The demo: both demo workspaces, the main one active. `downloads` as in
    /// [`State::with_downloads`].
    pub fn demo(
        app: Option<AppHandle<State>>,
        live: bool,
        tz: chrono_tz::Tz,
        downloads: Option<PathBuf>,
    ) -> State {
        let mut s = State::new(app, None, tz);
        s.demo = true;
        s.set_devices(Box::new(super::FakeDevices::default()));
        s.set_recording_supported(cfg!(target_os = "macos"));
        s.downloads = DownloadFolder::new(downloads);
        let prefs = s.settings.prefs();
        let cores = Core::demo_workspaces(live, tz, s.downloads.clone(), prefs, s.wake());
        s.add_cores(cores, None);
        s
    }

    /// The signed-in start: returns at once in the loading state. One workspace per team in
    /// `sessions.json`; reading each secret (which may wait on a Keychain prompt) and the cache
    /// run on that `Core`'s thread. With no session the sign-in screen shows. The workspace of
    /// the saved `active_team` is the active one, else the first.
    pub fn launch(
        app: Option<AppHandle<State>>,
        data_dir: PathBuf,
        sessions: impl SessionStore + Clone + Send + 'static,
        tz: chrono_tz::Tz,
    ) -> State {
        let mut s = State::new(app, None, tz);
        // Only a real-account run gets here: a headless run is demo only (`startup::run_mode`),
        // so it never reads the saved settings.
        s.load_settings(&data_dir);
        // The record buttons stay disabled until `main` gives it the real devices.
        s.set_recording_supported(cfg!(target_os = "macos"));
        s.apply_color_scheme();
        s.downloads = DownloadFolder::new(downloads_dir());
        s.downloads.set_chosen(s.settings.download_dir.clone());
        let (downloads, prefs) = (s.downloads.clone(), s.settings.prefs());
        let cores = Core::launch_all(data_dir, sessions, tz, downloads, prefs, s.wake());
        let active = s.settings.active_team.clone();
        s.add_cores(cores, active.as_deref());
        s
    }

    /// Starts `Core`, which wakes the UI after each publish. The workspace is appended, or
    /// replaces the one of the same team, and becomes the active one.
    pub(super) fn start_core(&mut self, source: Source, tz: chrono_tz::Tz) {
        self.demo |= matches!(source, Source::Demo { .. });
        let dir = match (&source, data_dir()) {
            (Source::Demo { .. }, _) => PathBuf::new(),
            (_, Ok(d)) => d,
            (_, Err(_)) => {
                self.signin = Signin::Failed(slack_auth::SIGNIN_FAILED_TEXT.to_string());
                return;
            }
        };
        self.stop_clip();
        let prefs = self.settings.prefs();
        let downloads = self.downloads.clone();
        let core = Core::start(dir, source, tz, downloads, prefs, self.wake());
        let team = core.view().team_id.clone();
        self.active = self.add_or_replace_core(core, &team);
        self.sync_focus();
    }

    /// Runs `f` with workspace `i` as the active one, then restores.
    pub(super) fn at<R>(&mut self, i: usize, f: impl FnOnce(&mut State) -> R) -> R {
        let before = std::mem::replace(&mut self.active, i);
        let out = f(self);
        self.active = before;
        out
    }

    /// The active workspace.
    pub(super) fn ws(&self) -> Option<&Workspace> {
        self.workspaces.get(self.active)
    }

    /// What the rail does with the workspaces' statuses (`slack_core::rail_policy`).
    pub(super) fn rail_policy(&self) -> RailPolicy {
        let statuses: Vec<Status> = self
            .workspaces
            .iter()
            .map(|w| w.view.status.clone())
            .collect();
        rail_policy(&statuses)
    }
}

/// Where the demo saves files: the Downloads folder when a person runs it, none under Claude Code
/// or in a headless run (`--snap` and the like). Tests never reach it.
pub fn demo_downloads(mode: RunMode) -> Option<PathBuf> {
    let agent = std::env::var_os("CLAUDECODE").is_some();
    (!agent && !mode.headless).then(downloads_dir).flatten()
}

/// The user's Downloads folder.
fn downloads_dir() -> Option<PathBuf> {
    let dirs = directories::UserDirs::new()?;
    Some(
        dirs.download_dir()
            .map_or_else(|| dirs.home_dir().join("Downloads"), PathBuf::from),
    )
}
