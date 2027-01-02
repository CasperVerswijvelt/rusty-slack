//! What the UI keeps of one window of a workspace.

use super::conv_ui::ConvUi;
use super::edit_flow::Return;
use super::*;

/// One window's part of [`WsUi`], which derefs to the one in turn: what it shows and what is
/// open in it. What the workspace's windows share (composer text, pictures, folds) is in
/// [`WsUi`]. An extra window has every field too: what only the main one shows stays empty.
pub struct WinUi {
    pub(super) id: WinId,
    /// The conversation of an extra window; `None` for the main one.
    pub(super) channel: Option<String>,
    /// The native window of an extra one.
    pub(super) native: super::conv_window::Native,
    /// The workspace's view as last published, until this extra window takes it.
    pub(super) next: Option<Arc<ViewState>>,
    /// While another window has its turn: the composers with the focus here.
    pub(super) focused_boxes: Vec<String>,
    /// What this window has a screen reader say at its next poll.
    pub(super) says: Vec<String>,
    /// Picks of the menu bar this window does at its next poll.
    pub(super) asked: Vec<slack_core::shortcuts::WindowAction>,
    /// The [`State::frame`] of an extra window between its turns, else the main one's.
    pub(super) frame: Frame,
    /// The `/collapse` or `/expand` this window last eased its rows for ([`Folds::seq`]).
    pub(super) folds_eased: u64,
    /// The last view published by the workspace's core: rows borrow from it while the UI draws.
    pub(super) view: Arc<ViewState>,
    /// The message being edited in place (D16).
    pub(super) editing: Option<Editing>,
    /// The `seq` of the newest refused edit taken (`ViewState::failed_edits`).
    pub(super) failed_edit_seen: u64,
    /// The shown conversation and its thread.
    pub(super) open: ConvUi,
    /// The autocomplete lists, one per composer that had a trigger.
    pub(super) ac: HashMap<String, autocomplete::AcUi>,
    /// The last `ViewState::gif_open` seen: a new one opens the GIF picker once.
    pub(super) gif_seq: u64,
    /// The emoji picker, while one is open.
    pub(super) picker: Option<emoji_picker::Picker>,
    /// The "Add emoji" dialog, while open.
    pub(super) emoji_add: Option<super::emoji_add::EmojiAddUi>,
    /// The reaction pill under the pointer, for its tooltip.
    pub(super) reaction_tip: Option<super::reaction_tip::Hovered>,
    /// The pill the keys came onto, and when: its tip waits.
    pub(super) reaction_due: Option<(super::reaction_tip::Hovered, f64)>,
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
    /// "Edit tabs", while open.
    pub(super) tabs_dialog: Option<super::edit_tabs::TabsDialog>,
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
    pub(super) confirm_alt: Option<super::alt_confirm::PendingAlt>,
    /// What a confirm is sending right now, and the questions answered for it.
    pub(super) answered: Option<super::absent_confirm::Answered>,
    /// Numbers the lists and groups "Add people" looks up.
    pub(super) add_people_seq: u64,
    /// The mark all read confirm is open: what gets the focus back.
    pub(super) confirm_mark_all: Option<(super::edit_flow::Return, slack_core::UnreadScope)>,
    /// An app's date and time pickers.
    pub(super) app_picker: super::controls::Pickers,
    /// The menu of an app's control that searches or takes several picks, while open.
    pub(super) control_popover: Option<super::controls::Popover>,
    /// What the list under the focused field last said (`list_counts`).
    pub(super) list_count: slack_core::ListCount,
    pub(super) long_paste: super::long_paste::LongPaste,
    #[cfg(feature = "test-support")]
    pub(super) list_said: Option<String>,
    /// An app's open dialog.
    pub(super) app_dialog: super::app_dialog::DialogUi,
    /// The scheduled message being edited in place.
    pub(super) scheduled_edit: Option<views::ScheduledEdit>,
    /// Folds on the move and when each turned, `None` until it has mounted (`folds.rs`).
    pub(super) folding: HashMap<String, Option<f64>>,
    /// The profile that just closed, drawn while the pane closes.
    pub(super) profile_closing: Option<FullProfileView>,
    /// The New message pane (Cmd+N), while open.
    pub(super) new_msg: Option<new_message::NewMessage>,
    /// A pane closed while its Send waited: it comes back if the Send fails.
    pub(super) new_msg_stash: Option<new_message::NewMessage>,
    /// The title bar search field and the paging of its results.
    pub(super) search: search::SearchUi,
    /// What the shown view (Unreads, Threads) keeps: focus, folds and paging.
    pub(super) view_ui: views::ViewUi,
    /// The same for the side list (DMs, Activity; D21).
    pub(super) side_ui: views::ViewUi,
    /// The Files view's filters, search field and picker.
    pub(super) files_ui: views::FilesUi,
    /// Attachments whose long text is expanded: `(message ts, attachment id)`.
    pub(super) shown_more: HashSet<(String, i64)>,
    /// The file or link row that holds the focus: only its actions are Tab stops.
    pub(super) row_actions_at: Option<String>,
    /// Presses of "Show N more rows" per table block, by the block's key.
    pub(super) table_presses: HashMap<String, usize>,
    /// The blocks whose table is wider than its box, which the keyboard can scroll.
    pub(super) wide_tables: HashSet<String>,
    /// The picture under the pointer, which plays while animations are off.
    pub(super) hovered_picture: Option<MediaKey>,
    /// The set-status modal (Cmd+Shift+Y), while open.
    pub(super) status_modal: Option<status_modal::StatusModal>,
    /// The calendar of the status dialog's date field.
    pub(super) status_calendar: rune_kit::DatePickerState,
    /// The confirm a command asked: its `seq` and the conversation selected then. It ends
    /// with a yes or no to core (`slash_open.rs`).
    pub(super) slash_confirm: Option<(u64, Option<String>)>,
    /// The details form `/rename` or `/description` (true) asked for, of this conversation,
    /// once the details are loaded. With the conversation selected when it asked.
    pub(super) slash_edit: Option<(String, bool, Option<String>)>,
    /// The custom date and time modal (schedule, Remind me), while open.
    pub(super) schedule_modal: Option<schedule_modal::ScheduleModal>,
    /// The element the profile popover hangs from.
    pub(super) profile_anchor: Option<String>,
    /// Where that element sits, in window points, once laid out.
    pub(super) profile_anchor_rect: Option<[f32; 4]>,
    /// The forward modal, while open.
    pub(super) forward: Option<forward::Forward>,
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
    pub(super) cleanup: Option<cleanup::Cleanup>,
    pub(super) section_find: Option<super::section_find::SectionFind>,
    /// The add-bookmark form waits for core's answer: the `bookmark_add.seq` it was sent after.
    pub(super) bookmark_wait: Option<u64>,
    /// Widths layout reported of the controls that are left out when they do not fit.
    pub(super) fit: fit::Fit,
}

impl WinUi {
    pub(super) fn new(id: WinId, channel: Option<String>) -> WinUi {
        let pane = Pane {
            win: id,
            slot: Slot::Channel,
        };
        WinUi {
            id,
            channel,
            native: Default::default(),
            next: None,
            focused_boxes: Vec::new(),
            says: Vec::new(),
            asked: Vec::new(),
            frame: Frame::extra(),
            folds_eased: 0,
            view: Arc::new(ViewState::default()),
            editing: None,
            failed_edit_seen: 0,
            open: ConvUi::new(),
            ac: HashMap::new(),
            gif_seq: 0,
            picker: None,
            emoji_add: None,
            reaction_tip: None,
            reaction_due: None,
            menu: None,
            form: None,
            snippet: Default::default(),
            long_paste: Default::default(),
            viewer: None,
            viewer_pane: pane,
            viewer_return: None,
            steps: None,
            pdf_page: Default::default(),
            viewer_thread: None,
            link_dialog: None,
            tabs_dialog: None,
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
            confirm_alt: None,
            answered: None,
            confirm_mark_all: None,
            app_picker: Default::default(),
            control_popover: None,
            list_count: Default::default(),
            #[cfg(feature = "test-support")]
            list_said: None,
            app_dialog: Default::default(),
            scheduled_edit: None,
            folding: HashMap::new(),
            profile_closing: None,
            new_msg: None,
            new_msg_stash: None,
            search: search::SearchUi::new(pane),
            view_ui: views::ViewUi::default(),
            side_ui: views::ViewUi::default(),
            files_ui: Default::default(),
            shown_more: HashSet::new(),
            row_actions_at: None,
            table_presses: HashMap::new(),
            wide_tables: HashSet::new(),
            hovered_picture: None,
            status_modal: None,
            status_calendar: Default::default(),
            slash_confirm: None,
            slash_edit: None,
            schedule_modal: None,
            profile_anchor: None,
            profile_anchor_rect: None,
            forward: None,
            list_opened: 0.0,
            details_confirm: None,
            details_confirm_for: None,
            details_confirm_alone: None,
            details_back: Return::Composer(pane),
            profile_edit: None,
            profile_edit_refocus: false,
            details_closing: false,
            leave_pending: None,
            rename_wait: None,
            member_search: TextEdit::default(),
            people: Default::default(),
            add_people: None,
            add_people_seq: 0,
            bulk: None,
            cleanup: None,
            section_find: None,
            bookmark_wait: None,
            fit: fit::Fit::default(),
        }
    }

    /// The pane `slot` of this window.
    pub(super) fn pane(&self, slot: Slot) -> Pane {
        Pane { win: self.id, slot }
    }

    /// Both panes of this window: the channel's, then the thread's.
    pub(super) fn panes(&self) -> [Pane; 2] {
        [Slot::Channel, Slot::Thread].map(|slot| self.pane(slot))
    }
}

impl State {
    /// [`State::panes`], and the card with the reply box.
    pub(super) fn box_panes(&self) -> Vec<Pane> {
        let mut panes = self.panes().to_vec();
        panes.extend(self.boxed_card(panes[0]));
        panes
    }
}
