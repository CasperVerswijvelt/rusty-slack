//! What the UI keeps for the shown conversation and its thread.

use super::*;
use rune::TextEdit;

impl State {
    /// The conversation `pane` shows, and in [`State::conv_ui`] what the UI keeps of it: those of
    /// the pane's window. One that is gone shows none.
    pub(super) fn conv(&self, pane: Pane) -> &ConvView {
        &self.win_ui(pane.win).view.open
    }

    pub(super) fn conv_ui(&self, pane: Pane) -> &ConvUi {
        &self.win_ui(pane.win).open
    }

    pub(super) fn conv_ui_mut(&mut self, pane: Pane) -> &mut ConvUi {
        &mut self.win_ui_mut(pane.win).open
    }

    /// What `pane`'s list and composer are about, in the published view.
    pub(super) fn pane_info(&self, pane: Pane) -> Option<PaneInfo<'_>> {
        self.slot_info(&self.win_ui(pane.win).view, pane.slot)
    }

    /// [`State::pane_info`] of `v`, a view before or after the published one.
    pub(super) fn slot_info<'a>(&self, v: &'a ViewState, slot: Slot) -> Option<PaneInfo<'a>> {
        match slot {
            Slot::Channel | Slot::Thread => pane_info_in(&v.open, slot),
            Slot::Card(id) => self.card_info(v, id),
        }
    }

    /// The box of `pane`'s composer.
    pub(super) fn composer_of(&self, pane: Pane) -> Option<&TextEdit> {
        self.composers.get(&self.pane_info(pane)?.id)
    }
}

/// The shown conversation's part of [`WinUi`].
pub(super) struct ConvUi {
    /// An edit box just got the focus unasked (a refused edit reopened, a dialog closed): its row
    /// is to be brought into view.
    pub(super) edit_reveal: Option<(Pane, String)>,
    /// The row whose edit box just closed: it eases its height back (the open one always does).
    pub(super) edit_glide: Option<String>,
    /// The message with keyboard focus: `(pane, composer id of the pane's conversation, ts)`.
    /// See [`State::focused_message`].
    pub(super) msg_focus: Option<(Pane, String, String)>,
    /// The focused message was deleted, and that is still to be said.
    pub(super) deleted_unsaid: bool,
    /// The row whose menu a key opened: it has the focus again when a key or a pick closes it.
    pub(super) menu_return: Option<(Pane, String, String)>,
    /// A menu that outlived a switch was closed by Esc, a press outside or a pick.
    pub(super) box_next: bool,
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
    pub(super) toolbar_room: toolbar_room::Room,
    /// The card whose box an update took with the focus in it (`thread_reply.rs`).
    pub(super) box_lost: Option<Pane>,
    /// The composer the focus is inside of (its box, any control in it), kept by the box's
    /// focus-within change: a click on one of its controls moves the focus off the text field
    /// for a moment, but not out of the box.
    pub(super) composer_within: Option<Pane>,
    /// The edit box the focus is inside of, as `composer_within` for the composer.
    pub(super) edit_within: Option<super::format_strip::Field>,
    pub(super) dm_told: super::dm_notice::Told,
    /// The thread pane: right of the channel, opens with the thread and closes with it.
    pub(super) thread_pane: PaneState,
    /// The rows whose saved toggle or fold is easing their height. Only they glide: rows that
    /// arrive or load land whole.
    pub(super) saved_glide: HashSet<String>,
    /// The right pane opened or closed since an edit box or a conversation did (see
    /// `messages::list_end`).
    pub(super) pane_turned: bool,
    /// The saved list landed and is not drawn yet (`State::saved_list_landing`).
    pub(super) saved_landing: bool,
    /// The messages in sight in the message list and in the thread's, top to bottom, as the lists
    /// last reported them.
    pub(super) shown_rows: Vec<String>,
    pub(super) shown_replies: Vec<String>,
    /// The item keys of the cards in sight in the Threads view, as its list last reported them.
    pub(super) shown_cards: Vec<String>,
    /// The last `ConvView::rows_asked` taken.
    pub(super) rows_asked: Option<u64>,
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
    /// The "Also send" checkbox of the reply composer.
    pub(super) thread_broadcast: bool,
    /// The thread (channel, root) whose card in the Threads view has the reply box.
    pub(super) card_box: Option<(String, String)>,
    /// The "Also send" checkbox of that box.
    pub(super) card_broadcast: bool,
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
    /// Set while an older page waits to be drawn: [`ConvUi::top_reports`] as it landed.
    pub(super) top_recheck: Option<u64>,
    /// How far the message list is from its end, as it last reported it.
    pub(super) list_from_end: f64,
    /// What the pill of each list has seen, and where the list stands.
    pub(super) pills: latest_pill::Pills,
    /// The oldest loaded ts an older page was last asked for: one request per page.
    pub(super) older_asked: Option<String>,
    /// The jump to a message: its flash and the newer page asked.
    pub(super) flash: jump::Flash,
    /// The scroll after a day jump (the day chip's menu).
    pub(super) day_jump: day_jump::DayJump,
    pub(super) channel_ui: super::channel_files::ChannelUi,
    /// The pane a file drag hovers: its "Upload to" tint shows.
    pub(super) drop_hover: Option<Pane>,
    /// The channel whose pinned list popover is open.
    pub(super) pins_open: Option<String>,
    /// Measured chip widths of the bookmarks bar, for its "More" split.
    pub(super) bookmark_bar: bookmarks::Measured,
}

impl ConvUi {
    /// The messages in sight in the list of `slot`.
    pub(super) fn shown(&self, slot: Slot) -> &[String] {
        match slot {
            Slot::Channel => &self.shown_rows,
            Slot::Thread => &self.shown_replies,
            // A card's rows are all drawn or none: nothing pages through them.
            Slot::Card(_) => &[],
        }
    }

    /// The "Also send" checkbox of the box in `slot`.
    pub(super) fn broadcast(&mut self, slot: Slot) -> &mut bool {
        match slot {
            Slot::Card(_) => &mut self.card_broadcast,
            Slot::Channel | Slot::Thread => &mut self.thread_broadcast,
        }
    }

    pub(super) fn also_sends(&self, slot: Slot) -> bool {
        match slot {
            Slot::Card(_) => self.card_broadcast,
            Slot::Channel | Slot::Thread => self.thread_broadcast,
        }
    }

    /// Nothing of the list eases any more: it ends as it does at rest (`messages::list_end`).
    pub(super) fn rest_list_end(&mut self) {
        self.saved_glide.clear();
        self.pane_turned = false;
    }

    pub(super) fn new() -> ConvUi {
        ConvUi {
            edit_reveal: None,
            edit_glide: None,
            msg_focus: None,
            deleted_unsaid: false,
            menu_return: None,
            box_next: false,
            last_message: None,
            bar_wait: None,
            bar_ask: None,
            bar_asks: 0,
            hover_msg: None,
            hover_prev: None,
            toolbar_room: Default::default(),
            box_lost: None,
            composer_within: None,
            edit_within: None,
            dm_told: Default::default(),
            // Closed until a thread opens. Dragging stops at the limits; the edge snaps to the
            // default (`thread_width_changed`).
            thread_pane: PaneState::new(theme::THREAD_W)
                .range(theme::THREAD_MIN_W, theme::THREAD_MAX_W)
                .auto_collapse(false)
                .collapsed(),
            saved_glide: HashSet::new(),
            pane_turned: false,
            saved_landing: false,
            shown_rows: Vec::new(),
            shown_replies: Vec::new(),
            shown_cards: Vec::new(),
            rows_asked: None,
            thread_dismissed: false,
            thread_input_focus: false,
            thread_blurred: None,
            layout_swap: false,
            layout_full: false,
            thread_closing: None,
            thread_broadcast: false,
            card_box: None,
            card_broadcast: false,
            at_bottom: None,
            thread_bottoms: HashMap::new(),
            reported: None,
            seen_sent: None,
            thread_seen_sent: None,
            near_top: false,
            top_reports: 0,
            top_recheck: None,
            list_from_end: 0.0,
            pills: Default::default(),
            older_asked: None,
            flash: jump::Flash::default(),
            day_jump: day_jump::DayJump::default(),
            channel_ui: Default::default(),
            drop_hover: None,
            pins_open: None,
            bookmark_bar: bookmarks::Measured::default(),
        }
    }
}
