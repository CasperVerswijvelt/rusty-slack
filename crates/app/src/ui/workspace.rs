//! What the UI keeps for each signed-in workspace.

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

/// The UI state of one workspace, which all its windows share. [`State`] derefs to the one of the
/// window in turn (or an empty one while there is none), and this to that window's [`WinUi`], so
/// code about "the open conversation" reads `self.view`, `self.open`, `self.composers` and so on.
pub struct WsUi {
    /// The window in turn: the main one, or the extra whose turn it is (`windows.rs`).
    /// Boxed: it is 28 KB, and debug builds copy a state several times over on a 2 MB stack.
    pub(super) win: Box<WinUi>,
    /// The workspace's other windows. While one has its turn, the main one stands in its place.
    pub(super) others: Vec<Box<WinUi>>,
    /// A test changed `view`: `settle` leaves it until the next refresh.
    #[cfg(feature = "test-support")]
    pub(super) faked: bool,
    /// [`Core::wakes`] when `view` was taken.
    #[cfg(feature = "test-support")]
    pub(super) taken_wakes: u64,
    /// Composer text per conversation id: app UI state, kept while the app runs.
    pub(super) composers: HashMap<String, TextEdit>,
    /// Boxes left with changed text, by conversation, kind of pane and message: any window that
    /// shows the message has it back.
    pub(super) parked_edits: HashMap<(String, Slot, String), Editing>,
    /// The edits an earlier run left whose box has not opened yet, each with whether it opens
    /// with its row, or only when its edit is started. `None`: core's not taken yet.
    pub(super) restored_edits: Option<Vec<(KeptEdit, bool)>>,
    /// The pane each saved edit came from, by ts: a refused one reopens there.
    pub(super) saved_edit_panes: HashMap<String, Pane>,
    /// The `seq` of the newest recording send taken (`ViewState::recordings_sent`).
    pub(super) recording_seen: u64,
    /// Avatars and previews: key to decoded image. Per workspace, so keys of two teams never mix.
    pub(super) media: media::Media,
    /// Who wrote what [`WsUi::take_typed`] moved here.
    pub(super) typed_by: Option<String>,
    /// The `seq` of the last Send of that pane core ended (`ViewState::new_message`).
    pub(super) new_msg_seq: u64,
    /// The pane an earlier run's Send left was opened (`ViewState::new_message_kept`).
    pub(super) new_msg_restored: bool,
    /// Which pictures are folded away (`media_fold.rs`).
    pub(super) folds: Folds,
    /// The `seq` of the newest composer restore applied (`ViewState::composer_restores`).
    pub(super) restored: u64,
    /// The same of the refused swaps (`ViewState::draft_reverts`).
    pub(super) reverted: u64,
    /// The saved drafts picked and still listed: `(composer key, id)`.
    pub(super) opening: Vec<(String, i64)>,
    /// The number of the last invite a window asked for (`ConvView::absent_invite`).
    pub(super) absent_requests: u64,
    /// The last `ViewState::open_status_seq` seen: a new value opens the status modal once.
    pub(super) status_seq: u64,
    /// The last `ViewState::slash_open` seen: a new one opens its target once.
    pub(super) slash_seq: u64,
    /// The `seq` of the last composer clear applied (`ViewState::composer_cleared`).
    pub(super) cleared: Option<u64>,
    /// How many snippets were sent (`snippet_modal/draft.rs`).
    pub(super) snippets_sent: u64,
    /// The `ViewState::taken_back` last told to a screen reader.
    pub(super) taken_back: u64,
    /// The window that shows the toast.
    pub(super) toast_in: WinId,
}

impl Deref for WsUi {
    type Target = WinUi;
    fn deref(&self) -> &WinUi {
        &self.win
    }
}

impl DerefMut for WsUi {
    fn deref_mut(&mut self) -> &mut WinUi {
        &mut self.win
    }
}

impl WsUi {
    /// What was typed and core does not keep moves to the workspace that takes over: the New
    /// message pane and the snippets. A pane whose Send waits comes back from core. Who signed
    /// in is known later: [`State::drop_typed_by_another`].
    pub(super) fn take_typed(&mut self, old: &mut WsUi) {
        let panes = [
            (&mut self.win.new_msg, &mut old.win.new_msg),
            (&mut self.win.new_msg_stash, &mut old.win.new_msg_stash),
        ];
        for (to, from) in panes {
            *to = from.take().filter(|n| !n.sending());
            if let Some(n) = to {
                n.blur();
            }
        }
        let wins = [&mut old.win].into_iter().chain(&mut old.others);
        (self.snippet).take_drafts(wins.map(|w| &mut w.snippet));
        self.typed_by = old.typed_by.take().or_else(|| old.view.self_id.clone());
    }

    pub(super) fn new(cache: media::SharedCache) -> WsUi {
        WsUi {
            win: Box::new(WinUi::new(WinId::MAIN, None)),
            others: Vec::new(),
            #[cfg(feature = "test-support")]
            faked: false,
            #[cfg(feature = "test-support")]
            taken_wakes: 0,
            composers: HashMap::new(),
            parked_edits: HashMap::new(),
            restored_edits: None,
            saved_edit_panes: HashMap::new(),
            recording_seen: 0,
            media: media::Media::new(cache),
            typed_by: None,
            new_msg_seq: 0,
            new_msg_restored: false,
            folds: Folds::default(),
            restored: 0,
            reverted: 0,
            opening: Vec::new(),
            absent_requests: 0,
            status_seq: 0,
            slash_seq: 0,
            cleared: None,
            snippets_sent: 0,
            taken_back: 0,
            toast_in: WinId::MAIN,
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
