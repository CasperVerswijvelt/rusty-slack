//! Taking the views `Core` publishes: focus, wake-ups, images and notifications.

use super::motion::Motion;
use super::saved_toggle::{pin_line_moved, saved_line_change, saved_toggled};
use super::side_pane::right_pane_open;
use super::theme::BOOKMARKS_BAR_H;
use super::views::info_in;
use super::window::status_fades;
use super::*;
use slack_core::{AddPhase, ChannelTab};

impl State {
    /// Takes a view published by workspace `i`, drawn or not.
    pub(super) fn take_view_at(&mut self, i: usize, view: Arc<ViewState>) {
        // The Preferences are the app's, not this workspace's.
        let hidden = i != self.active;
        let prefs = hidden.then(|| self.prefs.take());
        self.taking_hidden = hidden;
        self.at(i, |s| s.take_view(view));
        self.taking_hidden = false;
        for text in std::mem::take(&mut self.late_toasts) {
            self.command(Command::ShowToast { text });
        }
        if let Some(p) = prefs {
            self.prefs = p;
        }
    }

    /// Toasts `text`, on screen also when the view taken is a hidden workspace's.
    pub(super) fn toast_on_screen(&mut self, text: String) {
        if self.taking_hidden {
            self.late_toasts.push(text);
        } else {
            self.command(Command::ShowToast { text });
        }
    }

    /// Takes a published view. A conversation that just opened gets its composer focused (D18).
    pub(super) fn take_view(&mut self, view: Arc<ViewState>) {
        if self.in_main() {
            self.hold_view_taken(&view);
            self.side_hold_taken(&view);
        }
        // The sign-in screen takes over: nothing of the old workspace stays open behind it.
        if matches!(view.status, Status::SignedOut { .. } | Status::NoSession) {
            self.drop_app_popups();
            self.prefs = None;
            self.emoji_add = None;
            // Typed text stays where the sign-in screen does not cover it.
            if !(view.status.session_ended() && self.workspace_count() > 1) {
                self.form = None;
                self.creating = None;
            }
            self.browser = None;
            self.bulk = None;
            self.cleanup = None;
            self.section_find = None;
            self.search_closed_by_sign_in();
            if !view.status.session_ended() {
                self.new_msg_stash = None;
            }
        }
        self.drop_typed_by_another(&view);
        // Its section went, with the section or the workspace.
        (self.section_find).take_if(|f| view.sections.iter().all(|s| s.id != f.section));
        let typed = (self.new_message_taken(&view)).or_else(|| self.new_message_left(&view));
        if view.selected != self.view.selected {
            self.forget_clips(&view.team_id, self.win.id);
            // The first conversation a start shows leaves a restored pane alone.
            if self.view.selected.is_some() {
                self.drop_new_message();
            }
            self.open.saved_glide.clear();
            // An edit, menu or confirm belongs to the conversation it was opened in. The
            // edit waits there. The sidebar's menus belong to none.
            self.park_edit(true);
            self.open.edit_glide = None;
            self.drop_app_popups();
            self.menu_under_switch(view.selected_by);
            self.picker = None;
            self.close_day_calendar(self.pane(Slot::Channel));
            self.day_scroll_dropped();
            self.ac.clear();
            self.confirm_delete = None;
            self.confirm_file = None;
            self.confirm_broadcast = None;
            self.confirm_absent = None;
            self.confirm_alt = None;
            self.confirm_mark_all = None;
            self.open.pins_open = None;
            self.close_profile_from(false);
            // The list is a new one: it reports again.
            self.open.at_bottom = None;
            self.open.reported = None;
            self.open.near_top = false;
            self.open.older_asked = None;
            self.open.top_recheck = None;
            // Rune no longer draws the old composers, so none may keep the typing focus.
            for c in self.composers.values_mut() {
                c.focused = false;
            }
            if let Some(id) = &view.selected {
                self.composer_with(id, &view).focused = self.new_msg.is_none();
            }
        }
        // Older rows arrived above: the list keeps the same message in place, so it may no
        // longer be near the top. It reports again only on a change, so once they are drawn
        // without a report it still is (`recheck_top`).
        let oldest = |v: &ViewState| v.messages.first().map(|m| m.oldest_ts().to_string());
        if oldest(&self.view) != oldest(&view)
            && self.view.selected == view.selected
            && self.open.near_top
        {
            self.open.top_recheck = Some(self.open.top_reports);
            self.open.near_top = false;
        }
        self.restore_new_message(&view);
        self.apply_restore(&view);
        self.apply_reverts(&view);
        if let Some((id, typed)) = typed {
            self.append_typed(&id, &typed, &view);
        }
        if view.open_status_seq != self.status_seq {
            self.status_seq = view.open_status_seq;
            if self.asked_beside() {
                self.hand_to_main(|s, _| {
                    s.show_status_modal();
                });
            } else if !self.taking_hidden {
                self.show_status_modal();
            }
        }
        self.take_fold_all(&view);
        self.take_gif_open(&view);
        self.slash_open_hidden(&view);
        self.apply_cleared(&view);
        self.ac_view_taken(&view);
        self.view_swapped(&view);
        self.track_thread(&view);
        self.follow_runs(&view);
        self.drop_stale(&view);
        self.card_box_view_taken(&view);
        self.flash_view_taken(&view);
        self.day_scroll_taken(&view);
        self.keywords_view_taken(&view);
        self.search_field_follows(&view);
        let refocus = self.dialog_view_taken(&view);
        let added = matches!(view.emoji_add.phase, AddPhase::Done(_))
            && !matches!(self.view.emoji_add.phase, AddPhase::Done(_));
        let before = std::mem::replace(&mut self.view, view);
        if added {
            self.close_emoji_add();
        }
        if let Some(to) = refocus {
            self.restore_focus(to);
        }
        self.picker_emoji_taken(&before);
        self.snippets_taken(&before);
        // After the focus is back: the box that returns does not take it.
        self.take_restored_edits();
        self.reopen_parked_edit(&before);
        self.clip_view_taken();
        if !Arc::ptr_eq(&before, &self.view) {
            self.steps_view_taken();
        }
        self.take_failed_edits();
        self.unfocus_barred();
        self.track_browser();
        self.track_bookmark_add();
        self.track_scheduled_edit();
        self.track_bookmarks();
        self.track_create();
        self.track_details();
        self.track_pending_edit();
        self.channel_tab_taken(&before);
        self.track_profile_edit();
        self.check_shown_boxes(&before);
        self.layout_swapped();
        self.report_read(self.pane(Slot::Channel));
        self.load_older_if_needed(self.pane(Slot::Channel));
        self.search_view_taken();
        self.threads_page_if_needed();
        self.files_page_if_needed();
        self.channel_files_page_if_needed(self.pane(Slot::Channel));
        if self.in_main() {
            self.windows_taken();
            self.place_toast(&before);
        }
    }

    /// An edit, menu, picker or confirm whose message left the rows (a delete by someone else)
    /// closes with it, so Esc belongs to the list again.
    pub(super) fn drop_stale(&mut self, next: &ViewState) {
        let cards = self.cards.borrow().clone();
        let gone = |pane: Pane, ts: &str| {
            info_in(&cards, next, pane.slot).is_none_or(|p| !p.rows.iter().any(|m| m.ts == ts))
        };
        let left = self.editing.as_ref().filter(|e| gone(e.pane, &e.ts));
        if let Some((pane, focused)) = left.map(|e| (e.pane, e.edit.focused)) {
            // Its link dialog, which goes too, took the focus from it.
            let dialog =
                (self.link_dialog.as_ref()).is_some_and(|d| d.field == format_strip::Field::Edit);
            self.park_edit(true);
            // Its emoji picker goes with it. The composer gets the focus back only when the edit
            // or its picker had it: the user may be typing in the other pane.
            let picker = self
                .picker
                .take_if(|p| {
                    matches!(
                        &p.target,
                        emoji_picker::Target::Field(format_strip::Field::Edit, _)
                    )
                })
                .is_some();
            if picker || dialog || focused {
                self.focus_composer(pane);
            }
        }
        // The box that waits for the broadcast confirm is gone: the confirm goes with it, and
        // the box now in front gets the focus.
        let box_gone = |p: &mut super::broadcast_confirm::PendingSend| {
            info_in(&cards, next, p.pane.slot).is_none_or(|i| i.id != p.composer)
        };
        if self.confirm_broadcast.take_if(box_gone).is_some() {
            let pane = if next.thread.is_some() {
                self.pane(Slot::Thread)
            } else {
                self.pane(Slot::Channel)
            };
            if let Some(p) = pane_info_in(next, pane.slot) {
                self.composer_with(&p.id, next).focused = true;
            }
        }
        self.drop_stale_absent(next);
        // As those: the question goes with its box.
        let new_message = self.new_msg.is_some();
        let cards_box_gone = |p: &mut super::alt_confirm::PendingAlt| match &*p.composer {
            slack_core::NEW_MESSAGE_KEY => !new_message,
            id => info_in(&cards, next, p.pane.slot).is_none_or(|i| i.id != id),
        };
        self.confirm_alt.take_if(cards_box_gone);
        // The focused message was deleted: the focus goes back to its composer.
        if let Some((pane, ts)) = self
            .open
            .msg_focus
            .as_ref()
            .filter(|f| gone(f.0, &f.2))
            .map(|f| (f.0, f.2.clone()))
        {
            let removed = match (self.pane_info(pane), info_in(&cards, next, pane.slot)) {
                (Some(old), Some(new)) if old.id == new.id => slack_core::message_removed(
                    old.rows.iter().map(|m| &**m),
                    new.rows.iter().map(|m| &**m),
                    &ts,
                    &next.deleted_messages,
                ),
                _ => false,
            };
            self.open.deleted_unsaid |= removed;
            self.focus_composer(pane);
        }
        // Whether the control keyed `key` of message `ts` is still as `stamp` says. It left
        // with its message, which can be an ephemeral one, or by an update of it.
        let stands = |pane: Pane, ts: &str, key: &str, stamp| {
            let rows = info_in(&cards, next, pane.slot)
                .into_iter()
                .flat_map(|p| p.rows);
            let rows = rows.map(|m| &**m);
            let own = next.ephemerals.iter().map(|r| &r.message);
            rows.chain(own).any(|m| {
                m.ts == ts
                    && super::blocks::control_at(m, pane, key)
                        .is_some_and(|c| c.control.stamp == stamp)
            })
        };
        // The same for a control of a dialog (`None` as owner).
        let lost = |owner: &Option<(Pane, String)>, key: &str, stamp| match owner {
            Some((pane, ts)) => !stands(*pane, ts, key, stamp),
            None => !app_dialog::stands(next, key, stamp),
        };
        self.menu.take_if(|m| match m.owner() {
            Some(o) if !m.is_block_menu() => gone(o.0, &o.1),
            owner if m.is_block_menu() => m
                .anchor_key()
                .is_none_or(|k| lost(&owner.cloned(), k, m.stamp())),
            _ => false,
        });
        self.picker
            .take_if(|p| p.message().is_some_and(|(pane, ts)| gone(pane, ts)));
        self.confirm_delete.take_if(|c| gone(c.0, &c.2));
        self.confirm_file
            .take_if(|c| next.deleted_files.contains(&c.id));
        if self
            .confirm_use
            .as_ref()
            .is_some_and(|c| lost(&c.owner, &c.anchor, c.stamp))
        {
            self.drop_app_confirm();
        }
        self.app_picker
            .open
            .take_if(|p| lost(&p.owner, &p.anchor, p.control.stamp));
        self.control_popover_view_taken(next, lost);
    }

    /// The thread pane follows the view's thread: it opens with one and closes without. A thread
    /// that opens gets its reply composer focused; one that closes is drawn while the pane closes.
    pub(super) fn track_thread(&mut self, next: &ViewState) {
        let id = |v: &ViewState| {
            v.thread
                .as_ref()
                .map(|t| (t.channel.clone(), t.root_ts.clone()))
        };
        if id(next) != id(&self.view) {
            self.open.thread_dismissed = false;
            // A picker in the old thread goes with it (its messages: `drop_stale`).
            if self
                .picker
                .as_ref()
                .is_some_and(|p| p.pane() == Some(self.pane(Slot::Thread)))
            {
                self.picker = None;
            }
            self.close_profile_from(true);
            self.open.thread_broadcast = false;
            self.open.thread_closing = if next.thread.is_none() {
                self.view.thread.clone()
            } else {
                None
            };
            if let Some((channel, root)) = id(&self.view) {
                self.composer_mut(&composer_key(&channel, Some(&root)))
                    .focused = false;
            }
            if let Some((channel, root)) = id(next) {
                self.composer_with(&channel, next).focused = false;
                self.composer_with(&composer_key(&channel, Some(&root)), next)
                    .focused = true;
            } else if let Some(channel) = self.behind_right_pane(next) {
                self.composer_with(channel, next).focused = true;
            }
        }
        self.track_profile_pane(next);
        self.open.thread_pane.set_open(right_pane_open(next));
    }

    /// The profile in the right pane: a closed one is drawn while the pane closes, and its
    /// conversation's composer gets the focus, as after a thread.
    fn track_profile_pane(&mut self, next: &ViewState) {
        let id = |v: &ViewState| v.full_profile.as_ref().map(|p| p.user_id.clone());
        if id(next) != id(&self.view) {
            self.open.thread_dismissed = false;
        }
        if right_pane_open(next) {
            self.profile_closing = None;
        } else if let Some(p) = &self.view.full_profile {
            self.profile_closing = Some(p.clone());
            if let Some(channel) = self.behind_right_pane(next) {
                self.composer_with(channel, next).focused = true;
            }
        }
    }

    /// The conversation whose composer a closing right pane gives the focus to: the one that
    /// stays, unless something opened over the pane in this view (that has the focus) or hides
    /// the composer. A side list that was there already (DMs) does neither.
    fn behind_right_pane<'a>(&self, next: &'a ViewState) -> Option<&'a String> {
        let side = next.side.as_ref().map(|d| d.kind);
        next.selected
            .as_ref()
            .filter(|c| Some(*c) == self.view.selected.as_ref())
            .filter(|_| next.view.is_none() && self.new_msg.is_none())
            .filter(|_| side.is_none() || side == self.side_kind())
            .filter(|_| next.channel_tab == ChannelTab::Messages)
    }

    /// The list came within, or left, one screen of its top.
    pub(super) fn list_near_top(&mut self, pane: Pane, near: bool) {
        // A jump scrolls the list to its row first: the offset it mounts at is not the user's.
        let near = near && !self.flash_centring(pane);
        let ui = self.conv_ui_mut(pane);
        ui.near_top = near;
        ui.top_reports += 1;
        if !near {
            ui.older_asked = None;
        }
        self.load_older_if_needed(pane);
    }

    /// Whether the sign-in helper is running. For tests.
    #[cfg(feature = "test-support")]
    pub fn signing_in(&self) -> bool {
        self.signin == Signin::Running
    }

    /// Where notifications go from now on.
    pub fn set_notifier(&mut self, notifier: Arc<dyn Notifier>) {
        self.notifier = notifier;
    }

    /// Draws as if Increase Contrast were on (demo snaps, `RUSTY_SLACK_FORCE_CONTRAST=1`).
    pub fn force_increased_contrast(&mut self) {
        self.force_contrast = true;
    }

    /// At least one workspace has a saved session (the sign-in screen alone has none).
    pub fn has_workspace(&self) -> bool {
        !self.workspaces.is_empty()
    }

    /// Starts the daily release check. Only the real app calls this, never `launch`.
    pub fn set_update_checker(&mut self, checker: UpdateChecker) {
        // A notice arriving later redraws through the same wake-up as new data.
        checker.on_change(self.wake_animated());
        self.updates = Some(checker);
    }

    /// Near the top with older messages out there: asks for the page, once per oldest loaded
    /// message (D20). Not per row count: a page of join lines can add no row.
    pub(super) fn load_older_if_needed(&mut self, pane: Pane) {
        if !self.conv_ui(pane).near_top || !self.conv(pane).has_older {
            return;
        }
        let Some(oldest) = self.conv(pane).messages.first().map(|m| m.oldest_ts()) else {
            return;
        };
        if self.conv_ui(pane).older_asked.as_deref() != Some(oldest) {
            let oldest = Some(oldest.to_string());
            self.conv_ui_mut(pane).older_asked = oldest;
            self.command(Command::LoadOlder);
        }
    }

    /// An older page that changed nothing the list measures (all of it merged into a run, or
    /// rows that still do not fill the window) brings no scroll report: the list is still
    /// near its top, so the next page is asked for. A list that is not drawn reports nothing:
    /// the question waits until it is, for the next view or layout of the message area.
    pub(super) fn recheck_top(&mut self, pane: Pane, tx: &mut Tx) {
        if !self.conversation_drawn() {
            return;
        }
        let Some(reports) = self.conv_ui_mut(pane).top_recheck.take() else {
            return;
        };
        tx.after_presented(move |s: &mut State, _, _| {
            if s.conv_ui(pane).top_reports != reports {
                return;
            }
            if s.conversation_drawn() {
                s.conv_ui_mut(pane).near_top = true;
                s.load_older_if_needed(pane);
            } else {
                s.conv_ui_mut(pane).top_recheck = Some(reports);
            }
        });
    }

    /// Wakes the UI through `AppHandle` (callable from any thread) to take `Core`'s latest view.
    pub(super) fn wake(&self) -> impl Fn() + Clone + Send + Sync + 'static {
        self.waker(false)
    }

    /// [`State::wake`] for a core, which says what its publish means for the other windows.
    pub(super) fn core_wake(&self) -> impl Fn() + Clone + Send + Sync + 'static {
        let app = self.app.clone();
        move || {
            if let Some(app) = &app {
                app.update(|s, tx| {
                    // A test holding the core: a late publish (a draft's write) draws nothing.
                    #[cfg(feature = "test-support")]
                    if s.core_held {
                        return tx.live_only();
                    }
                    s.wake_core(tx, State::refresh)
                });
            }
        }
    }

    /// [`State::wake`] for a change that is a swap by itself (the update notice appearing): it
    /// fades through, unless it lands while the window is still appearing.
    fn wake_animated(&self) -> impl Fn() + Clone + Send + Sync + 'static {
        self.waker(true)
    }

    /// With `always_swap` unset, only a change of status (loading to ready, offline, error) is a
    /// swap that fades through; data arriving unprompted lands at once.
    fn waker(&self, always_swap: bool) -> impl Fn() + Clone + Send + Sync + 'static {
        let app = self.app.clone();
        move || {
            if let Some(app) = &app {
                app.update(move |s, tx| s.wake_refresh(tx, always_swap));
            }
        }
    }

    /// What the wake-up does in the UI thread: takes core's view and says which changes animate.
    /// A commit no input caused mounts and unmounts at once, so a change of status, and a modal
    /// that core shows or hides (details, /status, the channel browser, a form closing on
    /// success), ask for it. Content keyed through `switcher::instant`, such as a channel
    /// switch in the same commit (leaving from the details), stays instant.
    pub fn wake_refresh(&mut self, tx: &mut Tx, always_swap: bool) {
        self.wake_taking(tx, always_swap, State::refresh);
    }

    /// The wake-up that brings `view`: tests use it for one `Core` shows only in passing.
    #[cfg(feature = "test-support")]
    pub fn wake_with(&mut self, view: ViewState, tx: &mut Tx) {
        self.wake_taking(tx, false, |s| {
            s.faked = true;
            s.take_view(Arc::new(view));
            s.sync_pdf();
        });
    }

    pub(super) fn wake_taking(
        &mut self,
        tx: &mut Tx,
        always_swap: bool,
        take: impl FnOnce(&mut State),
    ) {
        let before = std::mem::discriminant(&self.view.status);
        let modals = self.modal_kinds();
        let lists = (
            self.browser_list_id(),
            self.pins_list_id(self.pane(Slot::Channel)),
        );
        let document = self.document_stage();
        let gifs_id = self.gif_list_id();
        let bodies = (self.group_list_id(), self.full_profile_body_id());
        let before_view = self.view.clone();
        let pane_before = pane_content(&self.view);
        let menu_body = self.control_popover_body();
        if self.in_main() {
            self.folds_eased = self.folds.seq();
        }
        let held = self.hold.rows.clone();
        let side_held = self.side_held();
        take(self);
        if self.in_main() {
            self.open_windows(tx);
        }
        self.add_people_taken(tx);
        self.recheck_top(self.pane(Slot::Channel), tx);
        self.announce_emoji_picture(&before_view, tx);
        self.answer_rows_asked(tx);
        self.announce_deleted(tx);
        // Also with no window to draw: what was sent must not come back at the next launch.
        // The app's part of the news is the main window's.
        if self.in_main() {
            self.take_recording_outcomes(tx);
            self.announce_messages(tx);
            self.announce_taken_back(tx);
        }
        self.say_step(tx);
        self.browser_more_taken(&before_view, tx);
        self.announce_ac_counts(tx);
        self.say_list_count(tx);
        self.announce_search(tx);
        let placed = self.dialog_focus(tx);
        let dialog_moved = self.dialog_moved(&before_view, placed, tx);
        let mut sidebar_moved = false;
        if self.in_main() {
            self.fold_sections(&before_view, &held, tx);
            self.fold_side_rows(&before_view, &side_held, tx);
            self.fold_drafts(&before_view, tx);
            sidebar_moved = self.section_glides(&before_view, tx);
            sidebar_moved |= self.chip_glides(&before_view, tx);
        }
        let jumped = self.apply_day_scroll(tx);
        self.apply_edit_reveal(tx);
        let swapped = std::mem::discriminant(&self.view.status) != before;
        let join_swapped = self.composer_bar_changed(&before_view, tx);
        self.card_box_gone(tx);
        self.hand_on(&before_view, tx);
        let notice_swapped = self.dm_notice_changed(&before_view, tx);
        // The channel browser, the pinned list and the large view of a text or a PDF fade from
        // loading to content (or a failure, and back), unless that lands while the surface is still appearing. A surface opening or closing is no swap:
        // closing the pins with the channel must not animate the whole commit.
        let (browser, pins) = (
            self.browser_list_id(),
            self.pins_list_id(self.pane(Slot::Channel)),
        );
        let list_swapped = (list_swap(lists.0, browser)
            || list_swap(lists.1, pins)
            || list_swap(document, self.document_stage()))
            && tx.clock() - self.list_opened >= Motion::MEDIUM.as_secs_f64();
        // So do the body of the group and profile dialogs and of an app control's menu.
        let dialog_swapped = (list_swap(bodies.0, self.group_list_id())
            || list_swap(bodies.1, self.full_profile_body_id()))
            && tx.clock() - self.list_opened >= Motion::MEDIUM.as_secs_f64();
        let menu_swapped = list_swap(menu_body, self.control_popover_body())
            && tx.clock() - self.list_opened >= Motion::MEDIUM.as_secs_f64();
        // Thread and profile, or one person and another, fade through in the open pane.
        let pane_swapped = list_swap(pane_before.as_deref(), pane_content(&self.view).as_deref());
        let gifs_swapped = list_swap(gifs_id.as_deref(), self.gif_list_id().as_deref());
        // A message saved or unsaved (any way: toolbar, menu, Later, another client) eases its
        // line, band and height; the same rows loading or a channel opening stay instant.
        let saved = saved_toggled(&before_view, &self.view);
        if let Some((ts, _)) = &saved {
            self.open.saved_glide = HashSet::from([ts.clone()]);
        }
        for below in saved.iter().flat_map(|(_, below)| below) {
            // The rows below stay where they are on screen (a list at its bottom stays there):
            // the toggled row grows or shrinks upwards.
            tx.keep_on_screen(below.clone());
        }
        // A "Pinned" line that comes or goes above the first row in sight grows it upwards,
        // away from what is being read. A list at its end stays there by itself.
        let pin = pin_line_moved(&before_view, &self.view, &self.open.shown_rows)
            .filter(|_| self.open.at_bottom == Some(false));
        if let Some((below, _)) = &pin {
            tx.keep_on_screen(below.clone());
        }
        let seq = self.folds.seq();
        let eased = std::mem::replace(&mut self.folds_eased, seq);
        let folded_all = match self.view.fold_all.clone() {
            Some(all) if seq != eased => self.ease_folds(Some(&all.channel), tx),
            _ => false,
        };
        let texts_moved = self.ease_texts(&before_view, tx);
        // A bookmarks bar that lands late takes its room from the top of the list: the list
        // scrolls by the bar's height in the same frame, so the rows stay where they show.
        let bar = bookmarks_bar_change(&before_view, &self.view);
        // With a dialog closing in the same commit (your own "Add a bookmark"), it eases as usual.
        if let Some(came) = bar.filter(|_| self.modal_kinds() == modals) {
            let by = f64::from(BOOKMARKS_BAR_H);
            if jumped {
                // The jump places the list itself.
            } else if came && self.open.at_bottom != Some(false) && !self.view.has_newer {
                // A list at its end goes to its new end. A step would let go of it when
                // something else grows in this same commit, such as a saved line.
                tx.scroll_to_bottom_instant(messages::LIST_KEY);
            } else if came {
                // This step replaces the hold of the rows below of a saved toggle or a pin line,
                // so it takes their lines' heights too.
                let line = saved_line_change(&saved, &self.view, &self.open.shown_rows);
                let pin = pin.map_or(0.0, |(_, taller)| taller);
                tx.scroll_by_f64(messages::LIST_KEY, None, Some(by + line + pin));
            } else if self.open.at_bottom == Some(false) {
                // The bar going gives its room back. A list at its end stays there by itself (a
                // step would let go of it). Nearer the end than the bar's height, Rune has
                // already clamped the list to its new end by the rest. A pin line's height
                // goes into the step, which replaces its hold.
                let pin = pin.map_or(0.0, |(_, taller)| taller);
                let step = by.min(self.open.list_from_end + pin);
                tx.scroll_by_f64(messages::LIST_KEY, None, Some(pin - step));
            }
            // Nothing may ease under the rows: the whole commit lands at once.
            tx.instant();
        } else if ((always_swap || swapped) && status_fades(tx))
            || folded_all
            || join_swapped
            || notice_swapped
            || self.modal_kinds() != modals
            || self.status_ended(&before_view)
            || self.channel_files_turned(&before_view)
            || list_swapped
            || menu_swapped
            || dialog_swapped
            || pane_swapped
            || dialog_moved
            || sidebar_moved
            || gifs_swapped
            || saved.is_some()
            || self.snippet_moved(&before_view)
            || texts_moved
        {
            tx.animated();
        }
    }

    /// Takes the latest published view from `Core`.
    pub fn refresh(&mut self) {
        self.refresh_where(|_| true);
    }

    pub(super) fn refresh_where(&mut self, take: impl Fn(&workspace::Workspace) -> bool) {
        #[cfg(feature = "test-support")]
        if self.core_held {
            return;
        }
        for i in 0..self.workspaces.len() {
            if !take(&self.workspaces[i]) {
                continue;
            }
            #[cfg(feature = "test-support")]
            {
                let w = &mut self.workspaces[i];
                (w.faked, w.taken_wakes) = (false, w.core.wakes());
            }
            let view = self.workspaces[i].core.view();
            self.take_view_at(i, view);
            let w = &self.workspaces[i];
            // A picture that came in may be one another window draws.
            self.beside_moved |= w.media.refresh(&w.core);
        }
        self.sync_pdf();
        self.apply_rail_policy();
        self.take_restored();
        self.post_notifications();
        self.update_badge();
    }

    /// `AppSpec.setup`: a finished decode wakes the app and rebuilds the view, which then draws
    /// the image instead of its placeholder.
    pub fn setup(&mut self, waker: Waker) {
        let wake = self.wake();
        self.set_image_cache(ImageCache::new(Arc::new(move || {
            waker();
            wake();
        })));
    }

    /// The cache avatars and previews decode in. Tests make their own: a headless run has no waker.
    #[doc(hidden)]
    pub fn set_image_cache(&mut self, cache: ImageCache) {
        self.media.set_cache(cache);
        for w in &self.workspaces {
            w.media.cache_changed();
        }
        self.idle.media.cache_changed();
        self.refresh();
    }

    /// Makes failed images due a retry. For tests.
    #[cfg(feature = "test-support")]
    pub fn expire_image_failures(&self) {
        for w in &self.workspaces {
            w.core.expire_media_failures();
        }
    }

    /// Core forgets its failed images, as its retry timer does. For tests.
    #[cfg(feature = "test-support")]
    pub fn retry_image_failures(&self) {
        for w in &self.workspaces {
            w.core.retry_media_failures();
        }
    }

    /// Nothing is waiting on core or the decoder, and the first data and saved set are in.
    pub fn images_settled(&self) -> bool {
        (self.workspaces.is_empty() || self.view.status != Status::Loading)
            && self.workspaces.iter().all(|w| w.media.settled())
            && self.pdf_settled()
            && self
                .workspaces
                .iter()
                .all(|w| w.view.status != Status::Ready || w.view.saved_loaded)
    }

    /// [`State::images_settled`], and every load the shell draws from (channel facts, stars,
    /// pins, bookmarks, counts) has arrived or failed and is in the view drawn: what
    /// `--snap --settle` waits for, with the kept recordings. A load nobody asked for or the source does not serve is
    /// not counted by core.
    pub fn shell_settled(&self) -> bool {
        // The count first, then the view: a load publishes before it stops counting, so a
        // zero count means the view read next already holds its result, and a drawn view
        // that is not core's latest has not taken it yet.
        let loaded = self
            .workspaces
            .iter()
            .all(|w| w.core.pending_loads() == 0 && Arc::ptr_eq(&w.view, &w.core.view()));
        let opened = self.open_requested.borrow().as_ref().is_none_or(|id| {
            self.ws().is_some_and(|w| {
                w.view.selected.as_deref() == Some(id.as_str())
                    || id.starts_with("dialog-") && w.view.dialog.is_some()
            })
        });
        loaded && opened && self.recordings_restored() && self.images_settled()
    }

    /// The team ids of the workspaces, in order, and the index of the active one. For tests.
    #[cfg(feature = "test-support")]
    pub fn workspace_teams(&self) -> (Vec<String>, usize) {
        let teams = self.workspaces.iter().map(|w| w.view.team_id.clone());
        (teams.collect(), self.active)
    }

    /// The view the UI draws.
    pub fn view_state(&self) -> &ViewState {
        &self.view
    }
}

/// Whether a list's content changed under a surface that stayed open: both ids exist and differ.
fn list_swap(before: Option<&str>, after: Option<&str>) -> bool {
    matches!((before, after), (Some(a), Some(b)) if a != b)
}

/// What the right pane shows, when it shows something.
fn pane_content(v: &ViewState) -> Option<String> {
    let profile = v.full_profile.as_ref();
    let thread = v.thread.as_ref().map(|_| "thread".to_string());
    profile.map(|p| format!("profile-{}", p.user_id)).or(thread)
}
