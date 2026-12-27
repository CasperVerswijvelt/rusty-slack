//! Commands to `Core` and the UI state around them: composers, drafts, settings, threads.

use super::richtext_edit::{doc_from_edit, edit_from_doc, empty_edit};
use super::side_pane::right_pane_open;
use super::*;
use slack_core::{Sending, ThemeChoice, VipCommand};

/// How many modals `State::modal_kinds` has a bit for; the details are bit 0, their confirm the last.
const MODAL_KINDS: usize = 33;

impl State {
    /// Sends `cmd` to `Core`.
    pub(super) fn command(&mut self, cmd: Command) {
        // Something else is about to fill the message area: the New message pane makes way.
        if new_message::replaces_pane(&cmd) {
            self.close_new_message();
        }
        self.arrange.sent(&cmd);
        self.drafts.sent_command(&cmd);
        if let Some(w) = self.ws() {
            w.core.send(cmd.clone());
        }
        let reads = matches!(
            cmd,
            Command::ViewedLatest { .. }
                | Command::ScrolledAway { .. }
                | Command::UnreadSeen { .. }
                | Command::CheckMembers { .. }
        );
        let draft = matches!(cmd, Command::SaveDraft { .. } | Command::KeepEdit { .. });
        let typing = matches!(cmd, Command::Typing { .. });
        let seen = matches!(cmd, Command::ConversationSeen(_) | Command::Notices(_));
        #[cfg(feature = "test-support")]
        if let Command::Files(files) = &cmd
            && let Some(team) = self.ws().map(|w| w.core.view().team_id.clone())
        {
            match files {
                slack_core::FilesCommand::NewMessageShown => self.pane_shown_teams.push(team),
                slack_core::FilesCommand::WindowOpened => self.opened_teams.push(team),
                _ => {}
            }
        }
        if let Some(sent) = &mut self.sent {
            if typing {
                self.sent_typing.push(cmd);
            } else if seen {
                self.sent_seen.push(cmd);
            } else if draft {
                self.sent_drafts.push(cmd);
            } else if reads {
                self.sent_reads.push(cmd);
            } else if let Command::Vip(VipCommand::SetSidebarHeld(held)) = cmd {
                self.sent_held.push(held);
            } else {
                sent.push(cmd);
            }
        }
    }

    /// Says that a file dialog could not be shown (no portal, for one).
    pub(super) fn file_dialog_failed(&mut self) {
        self.command(Command::ShowToast {
            text: "Couldn't open the file dialog. Try again.".to_string(),
        });
    }

    /// Asks `Core` to sync again (the "Try again" buttons).
    pub fn retry(&mut self) {
        self.command(Command::Refresh);
    }

    /// The composer of conversation `id`. A new one starts with the view's draft; one that
    /// exists is never touched, so live typing is not overwritten.
    pub(super) fn composer_mut(&mut self, id: &str) -> &mut TextEdit {
        let view = self.view.clone();
        self.composer_with(id, &view)
    }

    /// The composer as the text input reaches it. Once it holds the focus (a click gave it),
    /// a message focus is dropped, so none comes back when the composer blurs again.
    pub(super) fn composer_edit(&mut self, id: &str) -> &mut TextEdit {
        if self.composers.get(id).is_some_and(|c| c.focused) {
            self.msg_focus = None;
            self.composer_pane_focused(id);
        }
        self.composer_mut(id)
    }

    /// As [`State::composer_mut`], with the drafts of a view not yet taken.
    pub(super) fn composer_with(&mut self, id: &str, view: &ViewState) -> &mut TextEdit {
        self.composers.entry(id.to_string()).or_insert_with(|| {
            let draft = view
                .drafts
                .get(id)
                .map_or_else(Doc::default, |d| Doc::from_draft(d));
            edit_from_doc(&draft, &view.pill_names)
        })
    }

    /// The composer `id` changed: its text is the draft, saved by core after a pause.
    pub(super) fn draft_edited(&mut self, id: &str) {
        self.drafts.edited(id);
        let text = self.composers.get(id).map(|e| doc_from_edit(e).to_draft());
        if let Some(text) = text {
            self.command(Command::SaveDraft {
                key: id.to_string(),
                text,
            });
            self.check_members(id);
        }
    }

    /// A composer was edited: with text in it, tells the core you are typing (it throttles).
    pub(super) fn typing_edited(&mut self, pane: Pane, id: &str) {
        if self.composers.get(id).is_none_or(|e| e.text.is_empty()) {
            return;
        }
        let (channel, thread_ts) = match pane {
            Pane::Channel => (self.view.selected.clone(), None),
            Pane::Thread => match self.thread_shown() {
                Some(t) => (Some(t.channel.clone()), Some(t.root_ts.clone())),
                None => return,
            },
        };
        if let Some(channel) = channel {
            self.command(Command::Typing { channel, thread_ts });
        }
    }

    /// Writes the drafts still waiting out their delay (quit).
    pub fn flush_drafts(&self) {
        #[cfg(feature = "test-support")]
        self.flushes.set(self.flushes.get() + 1);
        for w in &self.workspaces {
            w.core.flush_drafts();
        }
    }

    /// The light or dark choice.
    #[cfg(feature = "test-support")]
    pub fn appearance(&self) -> slack_core::Appearance {
        self.settings.appearance
    }

    /// The zoom in percent.
    pub fn zoom_percent(&self) -> u16 {
        self.settings.zoom_percent
    }

    /// Where the settings are saved. For tests: the demo and snaps keep none.
    #[cfg(feature = "test-support")]
    pub fn set_settings_dir(&mut self, dir: PathBuf) {
        self.settings_dir = Some(dir);
    }

    /// Changes the settings (zoom, theme) and saves them. A failed save keeps the change for
    /// this run and says so; a newer toast replaces the older one, so repeats do not stack.
    pub(super) fn change_settings(&mut self, f: impl FnOnce(&mut Settings)) {
        self.save_changed(f);
    }

    /// [`State::change_settings`]; false when the save failed.
    fn save_changed(&mut self, f: impl FnOnce(&mut Settings)) -> bool {
        f(&mut self.settings);
        let failed = self
            .settings_dir
            .as_ref()
            .is_some_and(|dir| self.settings.save(dir).is_err());
        if failed {
            self.command(Command::ShowToast {
                text: "Couldn't save your settings. Try again.".to_string(),
            });
        }
        !failed
    }

    /// The theme of the workspace on screen.
    pub(super) fn theme_choice(&self) -> &ThemeChoice {
        self.settings.theme_for(&self.view.team_id)
    }

    /// Changes the theme of the workspace on screen (or of all, as the settings say) and saves.
    /// False when the save failed.
    pub(super) fn change_theme(&mut self, f: impl FnOnce(&mut ThemeChoice)) -> bool {
        let team = self.view.team_id.clone();
        self.save_changed(|s| {
            let mut choice = *s.theme_for(&team);
            f(&mut choice);
            s.set_theme_for(&team, choice);
        })
    }

    /// The `SaveDraft` and `KeepEdit` commands recorded since [`State::record_commands`].
    #[cfg(feature = "test-support")]
    pub fn sent_drafts(&self) -> &[Command] {
        &self.sent_drafts
    }

    /// Enter or the Send button of `pane`'s composer: sends its text and clears it. Blank text
    /// does nothing. Your own message jumps the list to the bottom, at once (D18). A reply is also
    /// sent to the channel when the "Also send" box is checked; the box is unchecked afterwards.
    pub(super) fn submit(&mut self, pane: Pane, tx: &mut Tx) {
        let Some(p) = pane_info(&self.view, pane) else {
            return;
        };
        let (channel, id, thread_ts, key) = (
            p.channel.to_string(),
            p.id,
            p.thread_ts.map(str::to_string),
            p.list_key,
        );
        // Pending files decide whether it may go (text is optional then); else the text does.
        let gate = self.files_gate(&id);
        let has_files = self
            .view
            .pending_files
            .get(&id)
            .is_some_and(|p| !p.files.is_empty());
        let edit = self.composer_mut(&id);
        let doc = doc_from_edit(edit);
        let doc = super::emoticons::sent(self.settings.emoticons, doc);
        // Enter and the button both come here.
        if !self.record_can_send(&id, gate, !doc.is_empty()) {
            return;
        }
        // A finished recording goes along as a file.
        let recording = self.ready_recording(&id);
        // A command that opens something or writes elsewhere runs beside waiting files; another
        // goes with them as their comment.
        let slash = slack_core::runs_beside_files(&doc)
            || !has_files && recording.is_none() && slack_core::is_slash_command(&doc);
        let how = Sending {
            thread: pane == Pane::Thread,
            also_to_channel: self.thread_broadcast,
            command: slash,
        };
        // `+:emoji:` alone, with nothing attached, is a reaction.
        if gate.is_none() && recording.is_none() && self.plus_react(pane, &id, &doc, tx) {
            return;
        }
        let answered = (self.answered.take()).filter(|a| *id == *a.composer && a.doc == doc);
        if answered.is_none() && self.ask_broadcast(pane, &id, &channel, &doc, how) {
            return;
        }
        let asked = answered.is_some_and(|a| a.absent);
        if !slash && !asked && self.ask_absent(pane, &id, &channel, &doc) {
            return;
        }
        let edit = self.composer_mut(&id);
        let focused = edit.focused;
        *edit = empty_edit();
        edit.focused = focused;
        self.long_paste.clear();
        // A `/` command runs; its reply comes back as an ephemeral row. With files the text is
        // their comment; GIFs stay in the strip.
        if slash {
            self.command(Command::RunSlash {
                conversation: channel,
                thread: thread_ts,
                doc,
            });
            tx.scroll_to_bottom_instant(&key);
            return;
        }
        // A reply with files may go to the channel too: core shares them (#54).
        let broadcast = pane == Pane::Thread && std::mem::take(&mut self.thread_broadcast);
        if let Some(recording) = recording {
            self.send_recording((pane, id.to_string(), recording), doc, broadcast, tx);
        } else {
            self.command(Command::SendDoc {
                conversation: channel,
                thread: thread_ts,
                doc,
                broadcast,
            });
        }
        tx.scroll_to_bottom_instant(&key);
    }

    /// The open thread, or the one that is closing.
    pub(super) fn thread_shown(&self) -> Option<&ThreadView> {
        self.view.thread.as_ref().or(self.thread_closing.as_ref())
    }

    /// [`State::pane_full`] with a thread in the pane.
    pub(super) fn thread_full(&self) -> bool {
        self.view.thread.is_some() && self.pane_full()
    }

    /// The right pane (a thread or a profile) does not fit beside the channel at its minimum
    /// width: it takes the whole message area (the sidebar stays) until it closes. Same sums as
    /// the split's own, so the split never hides a pane this does not show.
    pub(super) fn pane_full(&self) -> bool {
        let sidebar = if self.sidebar.is_open() {
            self.sidebar.width()
        } else {
            0.0
        };
        right_pane_open(&self.view)
            && !self.thread_dismissed
            && self.card_w > 0.0
            // Dragged past what fits, it stays beside until the release: its grip would go with
            // it, and the drag would never end.
            && !self.thread_pane.is_resizing()
            && self.card_w - sidebar - self.thread_pane.width() < theme::CHANNEL_MIN_W
    }

    /// The open conversation's pane is on screen: no pane view (Unreads, Threads) and no covering
    /// thread or "Files and links" tab hides it. What is not seen is not read, and the keys of the conversation (Esc,
    /// Cmd+J) leave it alone.
    pub(super) fn conversation_visible(&self) -> bool {
        !self.view_shown() && !self.pane_full() && !self.files_tab()
    }

    /// The open conversation is drawn: no search results or New message in its place either.
    pub(super) fn conversation_drawn(&self) -> bool {
        self.conversation_visible() && self.view.search.is_none() && self.new_msg.is_none()
    }

    /// A pane (New message, a view, the search results) opens: a thread or profile that covers
    /// the message area closes, so the pane shows.
    pub(super) fn uncover_thread(&mut self) {
        if self.pane_full() {
            self.thread_dismissed = true;
            self.close_right_pane();
        }
    }

    /// The reply composer's field gained or lost the focus, in frame `frame`.
    pub(super) fn thread_input_focus_changed(&mut self, focused: bool, frame: u64) {
        self.thread_blurred = (!focused && self.thread_input_focus).then_some(frame);
        self.thread_input_focus = focused;
    }

    /// The thread unmounts in frame `frame`. A layout swap (`layout_swapped` saw it, the thread
    /// still open) unmounts the focused reply composer: its blur in this frame or the one before is
    /// the swap's, so the memory keeps the focus. A blur from a press, a key or the window, and a
    /// close, leave none. `team` is the workspace the pane was built for: after a switch the
    /// pane that goes is the one of the workspace left, which says nothing about this one.
    pub(super) fn thread_unmounted(&mut self, team: &str, frame: u64) {
        if self.view.team_id != team {
            return;
        }
        let swap = std::mem::take(&mut self.layout_swap)
            && self.view.thread.is_some()
            && (self.thread_input_focus || self.thread_blurred.is_some_and(|b| frame - b <= 1));
        self.thread_input_focus = swap;
        // The field's own memory of the focus brings it back on the next mount: only a swap keeps it.
        if !swap && let Some(p) = pane_info(&self.view, Pane::Thread) {
            let id = p.id;
            self.composer_mut(&id).focused = false;
        }
        self.thread_blurred = None;
    }

    /// `thread_full` may have changed, whatever the cause (a resize, the sidebar, a pane edge, a
    /// thread opening or closing): the one place that follows, the panes' widths first. Core is told
    /// what is really visible. True when either changed.
    pub(super) fn layout_swapped(&mut self) -> bool {
        let fitted = self.fit_panes();
        let full = self.pane_full();
        if full == self.layout_full {
            return fitted;
        }
        self.layout_full = full;
        self.layout_swap = true;
        self.report_read();
        true
    }

    /// The thread mounted: after a swap its reply composer gets the focus back if it had it. It
    /// never takes the focus from anything else, as the memory is only of the reply composer.
    pub(super) fn thread_mounted(&mut self, tx: &mut Tx) {
        if self.thread_input_focus {
            tx.focus(format!("{}composer-input", Pane::Thread.prefix()), true);
        } else {
            // Spares the second view build Rune makes for a mount that changed something.
            tx.live_only();
        }
    }

    /// Closes the thread pane (the X, Cmd+.): `Core` drops the thread and the pane follows.
    pub(super) fn close_thread(&mut self) -> bool {
        if self.view.thread.is_none() {
            return false;
        }
        self.command(Command::CloseThread);
        true
    }

    /// The conversation `pane` shows.
    pub(super) fn pane_channel(&self, pane: Pane) -> Option<&str> {
        pane_info(&self.view, pane).map(|p| p.channel)
    }

    /// The text in the open thread's reply composer.
    #[cfg(feature = "test-support")]
    pub fn thread_composer_text(&self) -> &str {
        self.composer_text_of(Pane::Thread)
    }

    /// Takes `view` as `Core`'s next publish, as `refresh` would. For tests.
    #[cfg(feature = "test-support")]
    pub fn publish_view(&mut self, view: Arc<ViewState>) {
        self.faked = true;
        self.take_view(view);
        self.update_badge();
    }

    /// Whether a menu or modal of the app is open (D36): Esc belongs to it, not to the list.
    pub fn overlay_open(&self) -> bool {
        self.menu.is_some()
            || self.control_popover.is_some()
            || self.app_picker.open.is_some()
            || self.picker.is_some()
            || self.search.controls.is_open()
            || self.files_picker_open()
            || self.modal_open()
    }

    /// A dialog with a scrim is open: a modal that is not one of the small popovers.
    pub(super) fn dialog_open(&self) -> bool {
        self.modal_open()
            && !(self.rail_menu.is_some()
                || self.recent_open
                || self.day_calendar_open()
                || self.search.controls.is_open()
                || self.files_picker_open())
    }

    /// A modal is open: the rail keys must not switch workspace under it, and no other starts.
    pub(super) fn modal_open(&self) -> bool {
        self.view.details.is_some() || self.details_confirm.is_some() || self.stacked_modal_open()
    }

    /// Which modals are open, one bit each (the details included): a change means a modal
    /// appeared or went, even while another stays open.
    pub(super) fn modal_kinds(&self) -> u64 {
        let kinds: [bool; MODAL_KINDS] = [
            self.view.details.is_some(),
            self.prefs.is_some(),
            self.confirm_delete.is_some(),
            self.confirm_file.is_some(),
            self.confirm_section.is_some(),
            self.confirm_scheduled.is_some(),
            self.confirm_use.is_some(),
            self.confirm_broadcast.is_some(),
            self.confirm_absent.is_some(),
            self.confirm_mark_all.is_some(),
            self.confirm_sign_out.is_some(),
            self.bookmark_bar.confirm.is_some(),
            self.form.is_some(),
            self.link_dialog.is_some(),
            self.viewer.is_some(),
            self.status_modal.is_some(),
            self.schedule_modal.is_some(),
            self.forward.is_some(),
            self.add_people.is_some(),
            self.browser.is_some(),
            self.rail_menu.is_some(),
            self.recent_open,
            self.day_calendar_open(),
            self.view.dialog.is_some(),
            self.search.controls.is_open() || self.files_picker_open(),
            self.shortcut_list.is_some(),
            self.snippet.is_open(),
            self.view.group.is_some(),
            self.profile_edit_shown().is_some(),
            self.bulk.is_some(),
            self.emoji_add.is_some(),
            self.drafts.confirm.is_some(),
            self.details_confirm.is_some(),
        ];
        kinds
            .iter()
            .enumerate()
            .fold(0, |bits, (i, on)| bits | (u64::from(*on) << i))
    }

    /// A modal other than the details is open: the details' own dialogs wait for it.
    pub(super) fn stacked_modal_open(&self) -> bool {
        // Not the details (bit 0) nor their own confirm (the last bit): those are not stacked.
        let own = 1 | 1 << (MODAL_KINDS - 1);
        self.modal_kinds() & !own != 0
    }

    /// The id of the scheduled message being edited in place.
    #[cfg(feature = "test-support")]
    pub fn scheduled_editing(&self) -> Option<&str> {
        self.scheduled_edit.as_ref().map(|e| e.id())
    }

    /// The text in the scheduled message's edit field.
    #[cfg(feature = "test-support")]
    pub fn scheduled_edit_text(&self) -> Option<&str> {
        self.scheduled_edit.as_ref().map(|e| e.edit.text.as_str())
    }

    /// The ts of the message being edited in place.
    #[cfg(feature = "test-support")]
    pub fn editing(&self) -> Option<&str> {
        self.editing.as_ref().map(|e| e.ts.as_str())
    }

    /// The text in the inline edit field.
    #[cfg(feature = "test-support")]
    pub fn edit_field_text(&self) -> Option<&str> {
        self.editing.as_ref().map(|e| e.edit.text.as_str())
    }

    /// Fills the open conversation's composer with `doc` and focuses it, as typing it would.
    #[cfg(feature = "test-support")]
    pub fn set_composer_doc(&mut self, doc: &Doc) {
        if let Some(id) = pane_info(&self.view, Pane::Channel).map(|p| p.id) {
            let mut edit = edit_from_doc(doc, &self.view.pill_names);
            edit.focused = true;
            self.composers.insert(id, edit);
        }
    }

    /// The document in the inline edit field.
    #[cfg(feature = "test-support")]
    pub fn edit_field_doc(&self) -> Option<Doc> {
        self.editing.as_ref().map(|e| doc_from_edit(&e.edit))
    }

    /// Opens the thread with root `ts`.
    pub(super) fn open_thread(&mut self, ts: &str) {
        if let Some(channel) = self.view.selected.clone() {
            self.command(Command::OpenThread {
                channel,
                ts: ts.to_string(),
            });
        }
    }

    /// The sent message `ts` of `pane`'s list.
    pub(super) fn message_in(&self, pane: Pane, ts: &str) -> Option<&MessageRow> {
        pane_info(&self.view, pane)?
            .rows
            .iter()
            .map(|m| &**m)
            .find(|m| m.ts == ts && m.send_state == SendState::Sent)
    }

    /// The message with keyboard focus and its pane: set while its row is there, no edit box,
    /// no composer and not the search field holds the focus and the list is shown (no
    /// search results over it).
    pub(super) fn focused(&self) -> Option<(Pane, &str)> {
        let (pane, id, ts) = self.msg_focus.as_ref()?;
        let p = pane_info(&self.view, *pane)?;
        let list_shown = self.view.search.is_none() && !self.search.field.focused;
        let typing = self.composers.values().any(|c| c.focused);
        let tabbed = *pane == Pane::Channel && self.files_tab();
        let free = !self.edit_focused() && !typing && !tabbed && !self.overlay_open();
        (p.id == *id && list_shown && free).then_some(())?;
        self.message_in(*pane, ts).map(|m| (*pane, m.ts.as_str()))
    }

    /// Whether message `ts` of `pane` has keyboard focus.
    pub(super) fn is_message_focused(&self, pane: Pane, ts: &str) -> bool {
        self.focused() == Some((pane, ts))
    }

    /// The message with keyboard focus, in either pane.
    #[cfg(feature = "test-support")]
    pub fn focused_message(&self) -> Option<&str> {
        self.focused().map(|(_, ts)| ts)
    }

    /// The message the open emoji picker is for.
    #[cfg(feature = "test-support")]
    pub fn picker_message(&self) -> Option<&str> {
        self.picker.as_ref()?.message().map(|(_, ts)| ts)
    }

    /// Gives message `ts` of `pane` the keyboard focus and brings it into view at once.
    pub(super) fn focus_message(&mut self, pane: Pane, ts: &str, tx: &mut Tx) {
        let Some(p) = pane_info(&self.view, pane) else {
            return;
        };
        let (scope, key) = jump::centre_target(pane, p.channel, &self.element_ts(pane, ts));
        let id = p.id.clone();
        self.composer_mut(&id).focused = false;
        tx.blur();
        (self.real_focus, self.focus_in_row, self.bar_ask) = (false, false, None);
        tx.scroll_center_unless_visible_in_instant(scope, key);
        if pane == Pane::Channel {
            self.last_message = Some((id.clone(), ts.to_string()));
        }
        self.msg_focus = Some((pane, id, ts.to_string()));
    }

    /// Up in an empty composer: focuses the newest message of `pane`. False when there is none.
    pub(super) fn focus_newest_message(&mut self, pane: Pane, tx: &mut Tx) -> bool {
        let ts = pane_info(&self.view, pane)
            .and_then(|p| slack_core::newest_message(p.rows).map(str::to_string));
        ts.is_some_and(|ts| {
            self.focus_message(pane, &ts, tx);
            true
        })
    }

    /// Whether the open conversation's composer holds the focus.
    #[cfg(feature = "test-support")]
    pub fn composer_focused(&self) -> bool {
        pane_info(&self.view, Pane::Channel)
            .and_then(|p| self.composers.get(&p.id))
            .is_some_and(|e| e.focused)
    }

    /// The text in the open conversation's composer.
    pub fn composer_text(&self) -> &str {
        self.composer_text_of(Pane::Channel)
    }

    /// The document in the open conversation's composer.
    #[cfg(feature = "test-support")]
    pub fn composer_doc(&self) -> Doc {
        pane_info(&self.view, Pane::Channel)
            .and_then(|p| self.composers.get(&p.id))
            .map_or_else(Doc::default, doc_from_edit)
    }

    /// The document in the open thread's reply composer.
    #[cfg(feature = "test-support")]
    pub fn thread_composer_doc(&self) -> Doc {
        pane_info(&self.view, Pane::Thread)
            .and_then(|p| self.composers.get(&p.id))
            .map_or_else(Doc::default, doc_from_edit)
    }

    pub(super) fn composer_text_of(&self, pane: Pane) -> &str {
        pane_info(&self.view, pane)
            .and_then(|p| self.composers.get(&p.id))
            .map_or("", |e| e.text.as_str())
    }

    /// Demo only: the next simulated event of workspace `team`, drawn or not.
    #[cfg(feature = "test-support")]
    pub fn demo_tick_in(&self, team: &str) {
        self.send_to(team, Command::DemoTick);
    }

    /// Asks workspace `team`'s core to open a channel, drawn or not.
    #[cfg(feature = "test-support")]
    pub fn open_channel_in(&self, team: &str, id: &str) {
        self.send_to(team, Command::OpenChannel(id.to_string()));
    }

    #[cfg(feature = "test-support")]
    pub(super) fn send_to(&self, team: &str, cmd: Command) {
        if let Some(w) = self.workspaces.iter().find(|w| w.view.team_id == team) {
            w.core.send(cmd);
        }
    }

    /// Sends `cmd` as a control would.
    #[cfg(feature = "test-support")]
    #[doc(hidden)]
    pub fn send(&mut self, cmd: Command) {
        self.command(cmd);
    }

    /// Starts recording every command sent to `Core`, for tests.
    #[cfg(feature = "test-support")]
    pub fn record_commands(&mut self) {
        self.sent = Some(Vec::new());
        *self.media_sent.borrow_mut() = Some(Vec::new());
        *self.focus_sent.borrow_mut() = Some(Vec::new());
    }

    /// The `(team, shown)` focus values sent since [`State::record_commands`].
    #[cfg(feature = "test-support")]
    pub fn focus_sent(&self) -> Vec<(String, bool)> {
        self.focus_sent.borrow().clone().unwrap_or_default()
    }

    /// The sidebar holds told to core since [`State::record_commands`].
    #[cfg(feature = "test-support")]
    pub fn sent_held(&self) -> &[bool] {
        &self.sent_held
    }

    /// The read-position reports recorded since [`State::record_commands`].
    #[cfg(feature = "test-support")]
    pub fn sent_reads(&self) -> &[Command] {
        &self.sent_reads
    }

    /// The `Typing` commands recorded since [`State::record_commands`].
    #[cfg(feature = "test-support")]
    pub fn sent_typing(&self) -> &[Command] {
        &self.sent_typing
    }

    /// The `ConversationSeen` commands recorded since [`State::record_commands`].
    #[cfg(feature = "test-support")]
    pub fn sent_seen(&self) -> &[Command] {
        &self.sent_seen
    }

    /// The commands recorded since [`State::record_commands`], except the read-position
    /// reports ([`State::sent_reads`], [`State::sent_seen`]) and typing
    /// ([`State::sent_typing`]).
    #[cfg(feature = "test-support")]
    pub fn sent_commands(&self) -> &[Command] {
        self.sent.as_deref().unwrap_or_default()
    }

    /// The teams told their New message pane is shown, since [`State::record_commands`].
    #[cfg(feature = "test-support")]
    pub fn pane_shown_teams(&self) -> &[String] {
        &self.pane_shown_teams
    }

    /// The teams told their boxes came on screen, from the start.
    #[cfg(feature = "test-support")]
    pub fn opened_teams(&self) -> &[String] {
        &self.opened_teams
    }

    /// Takes `cores` as [`State::launch`] does, so a test can have their views ready first.
    #[cfg(feature = "test-support")]
    pub fn add_launched(&mut self, cores: Vec<Core>, preferred: Option<&str>) {
        self.add_cores(cores, preferred, true);
    }

    /// As [`State::publish_view`] for workspace `team`, drawn or not.
    #[cfg(feature = "test-support")]
    pub fn publish_view_in(&mut self, team: &str, view: Arc<ViewState>) {
        if let Some(i) = self.workspaces.iter().position(|w| w.view.team_id == team) {
            self.workspaces[i].faked = true;
            self.take_view_at(i, view);
        }
    }

    /// Changes the view in place, until the next publish. Tests and scene snaps use it to show
    /// a state `Core` cannot be made to produce on demand (a failed send).
    #[cfg(feature = "test-support")]
    pub fn edit_view(&mut self, f: impl FnOnce(&mut ViewState)) {
        self.faked = true;
        f(Arc::make_mut(&mut self.view));
    }

    /// As [`State::edit_view`] for workspace `team`, drawn or not.
    #[cfg(feature = "test-support")]
    pub fn edit_view_in(&mut self, team: &str, f: impl FnOnce(&mut ViewState)) {
        if let Some(w) = self.workspaces.iter_mut().find(|w| w.view.team_id == team) {
            w.faked = true;
            f(Arc::make_mut(&mut w.ui.view));
        }
    }

    /// Workspace `team`'s view, drawn or not. For tests.
    #[cfg(feature = "test-support")]
    pub fn view_in(&self, team: &str) -> Option<&ViewState> {
        let w = self.workspaces.iter().find(|w| w.view.team_id == team)?;
        Some(&w.view)
    }

    /// Adds the second demo workspace to a single-workspace demo (scene snaps).
    #[cfg(feature = "test-support")]
    pub fn add_second_demo(&mut self) {
        let source = Source::Demo {
            live: false,
            workspace: slack_core::DemoWorkspace::Second,
        };
        let core = Core::start(
            PathBuf::new(),
            source,
            chrono_tz::Tz::UTC,
            None,
            self.settings.prefs(),
            self.wake(),
        );
        self.add_core(core);
    }

    /// Demo only: the next simulated event at once (scene snaps).
    #[cfg(feature = "test-support")]
    pub fn demo_tick(&mut self) {
        self.command(Command::DemoTick);
    }

    /// Demo only: `count` messages arrive in the open conversation while the link is down.
    #[cfg(feature = "test-support")]
    pub fn demo_miss(&mut self, count: usize) {
        self.command(Command::DemoMiss(count));
    }

    /// Asks `Core` to open a channel; the result arrives through the wake-up.
    pub fn open_channel(&self, id: &str) {
        self.drafts.drop_intent();
        if let Some(w) = self.ws() {
            // Only a row core will open: an unknown id is refused, nothing to wait for.
            // A demo dialog id opens its dialog instead (`demo/dialogs.rs`).
            if id.starts_with("dialog-") || w.view.jump_items().iter().any(|j| j.id == id) {
                *self.open_requested.borrow_mut() = Some(id.to_string());
            }
            w.core.send(Command::OpenChannel(id.to_string()));
        }
    }
}
