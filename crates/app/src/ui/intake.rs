//! Taking the views `Core` publishes: focus, wake-ups, images and notifications.

use super::folds::row_fold;
use super::motion::Motion;
use super::saved_toggle::{saved_line_change, saved_toggled};
use super::side_pane::right_pane_open;
use super::theme::BOOKMARKS_BAR_H;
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
        self.hold_view_taken(&view);
        self.side_hold_taken(&view);
        // The sign-in screen takes over: nothing of the old workspace stays open behind it.
        if matches!(view.status, Status::SignedOut { .. } | Status::NoSession) {
            self.drop_app_popups();
            self.prefs = None;
            self.emoji_add = None;
            self.form = None;
            self.creating = None;
            self.browser = None;
            self.bulk = None;
            self.search_closed_by_sign_in();
            self.new_msg_stash = None;
        }
        let typed = (self.new_message_taken(&view)).or_else(|| self.new_message_left(&view));
        if view.selected != self.view.selected {
            self.forget_clips(&view.team_id);
            // The first conversation a start shows leaves a restored pane alone.
            if self.view.selected.is_some() {
                self.drop_new_message();
            }
            self.saved_glide.clear();
            // An edit, menu or confirm belongs to the conversation it was opened in. The
            // edit waits there.
            self.park_edit(true);
            self.edit_glide = None;
            self.drop_app_popups();
            self.menu = None;
            self.picker = None;
            self.close_day_calendar();
            self.day_scroll_dropped();
            self.ac.clear();
            self.confirm_delete = None;
            self.confirm_file = None;
            self.confirm_broadcast = None;
            self.confirm_absent = None;
            self.confirm_mark_all = None;
            self.pins_open = None;
            self.close_profile_from(false);
            // The list is a new one: it reports again.
            self.at_bottom = None;
            self.reported = None;
            self.near_top = false;
            self.older_asked = None;
            self.top_recheck = None;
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
            && self.near_top
        {
            self.top_recheck = Some(self.top_reports);
            self.near_top = false;
        }
        self.restore_new_message(&view);
        self.apply_restore(&view);
        if let Some((id, typed)) = typed {
            self.append_typed(&id, &typed, &view);
        }
        if view.open_status_seq != self.status_seq {
            self.status_seq = view.open_status_seq;
            if !self.taking_hidden {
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
        self.report_read();
        self.load_older_if_needed();
        self.search_view_taken();
        self.threads_page_if_needed();
        self.files_page_if_needed();
        self.channel_files_page_if_needed();
    }

    /// An edit, menu, picker or confirm whose message left the rows (a delete by someone else)
    /// closes with it, so Esc belongs to the list again.
    pub(super) fn drop_stale(&mut self, next: &ViewState) {
        let gone = |pane: Pane, ts: &str| {
            pane_info(next, pane).is_none_or(|p| !p.rows.iter().any(|m| m.ts == ts))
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
            pane_info(next, p.pane).is_none_or(|i| i.id != p.composer)
        };
        if self.confirm_broadcast.take_if(box_gone).is_some() {
            let pane = if next.thread.is_some() {
                Pane::Thread
            } else {
                Pane::Channel
            };
            if let Some(p) = pane_info(next, pane) {
                self.composer_with(&p.id, next).focused = true;
            }
        }
        self.drop_stale_absent(next);
        // The focused message was deleted: the focus goes back to its composer.
        if let Some(pane) = self
            .msg_focus
            .as_ref()
            .filter(|f| gone(f.0, &f.2))
            .map(|f| f.0)
        {
            self.focus_composer(pane);
        }
        // Whether the control keyed `key` of message `ts` is still as `stamp` says. It left
        // with its message, which can be an ephemeral one, or by an update of it.
        let stands = |pane: Pane, ts: &str, key: &str, stamp| {
            let rows = pane_info(next, pane).into_iter().flat_map(|p| p.rows);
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
            self.thread_dismissed = false;
            // A picker in the old thread goes with it (its messages: `drop_stale`).
            if self
                .picker
                .as_ref()
                .is_some_and(|p| p.pane() == Pane::Thread)
            {
                self.picker = None;
            }
            self.close_profile_from(true);
            self.thread_broadcast = false;
            self.thread_closing = if next.thread.is_none() {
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
        self.thread_pane.set_open(right_pane_open(next));
    }

    /// The profile in the right pane: a closed one is drawn while the pane closes, and its
    /// conversation's composer gets the focus, as after a thread.
    fn track_profile_pane(&mut self, next: &ViewState) {
        let id = |v: &ViewState| v.full_profile.as_ref().map(|p| p.user_id.clone());
        if id(next) != id(&self.view) {
            self.thread_dismissed = false;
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
    pub(super) fn list_near_top(&mut self, near: bool) {
        // A jump scrolls the list to its row first: the offset it mounts at is not the user's.
        let near = near && !self.flash_centring();
        self.near_top = near;
        self.top_reports += 1;
        if !near {
            self.older_asked = None;
        }
        self.load_older_if_needed();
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

    /// A notification was clicked: open its conversation, and its thread when it has one. The
    /// caller brings the window forward.
    pub fn notification_clicked(&mut self, channel: &str, thread_ts: Option<&str>) {
        self.command(Command::OpenChannel(channel.to_string()));
        if let Some(ts) = thread_ts {
            self.command(Command::OpenThread {
                channel: channel.to_string(),
                ts: ts.to_string(),
            });
        }
    }

    /// As [`State::notification_clicked`] for a notification of workspace `team`: it becomes the
    /// active one first.
    pub fn notification_clicked_in(&mut self, team: &str, channel: &str, thread_ts: Option<&str>) {
        // A team that is no longer a workspace has nothing to open.
        let Some(i) = self.workspaces.iter().position(|w| w.view.team_id == team) else {
            return;
        };
        let menu_was_open = self.set_active(i);
        self.blur_on_mount(menu_was_open);
        self.notification_clicked(channel, thread_ts);
    }

    /// Posts what every workspace's `Core` raised since the last wake.
    pub(super) fn post_notifications(&self) {
        let statuses: Vec<Status> = self
            .workspaces
            .iter()
            .map(|w| w.view.status.clone())
            .collect();
        let count = signed_in_count(&statuses);
        let mut notes = Vec::new();
        for w in &self.workspaces {
            let name = &w.view.workspace_name;
            let new = w.core.take_notifications().into_iter();
            notes.extend(new.map(|n| n.named_for(name, count)));
        }
        self.deliver_notifications(&notes);
    }

    /// Posts `notes`, taken together: they make one sound.
    pub fn deliver_notifications(&self, notes: &[slack_core::Notification]) {
        let mut notes = notes.to_vec();
        let sound = slack_core::batch_sounds(&mut notes);
        notes.iter().for_each(|n| self.notifier.post(n));
        if let Some(sound) = sound {
            self.sound_player.play(sound);
        }
    }

    /// Near the top with older messages out there: asks for the page, once per oldest loaded
    /// message (D20). Not per row count: a page of join lines can add no row.
    pub(super) fn load_older_if_needed(&mut self) {
        if !self.near_top || !self.view.has_older {
            return;
        }
        let Some(oldest) = self.view.messages.first().map(|m| m.oldest_ts()) else {
            return;
        };
        if self.older_asked.as_deref() != Some(oldest) {
            self.older_asked = Some(oldest.to_string());
            self.command(Command::LoadOlder);
        }
    }

    /// An older page that changed nothing the list measures (all of it merged into a run, or
    /// rows that still do not fill the window) brings no scroll report: the list is still
    /// near its top, so the next page is asked for. A list that is not drawn reports nothing:
    /// the question waits until it is, for the next view or layout of the message area.
    pub(super) fn recheck_top(&mut self, tx: &mut Tx) {
        if !self.conversation_drawn() {
            return;
        }
        let Some(reports) = self.top_recheck.take() else {
            return;
        };
        tx.after_presented(move |s: &mut State, _, _| {
            if s.top_reports != reports {
                return;
            }
            if s.conversation_drawn() {
                s.near_top = true;
                s.load_older_if_needed();
            } else {
                s.top_recheck = Some(reports);
            }
        });
    }

    /// Wakes the UI through `AppHandle` (callable from any thread) to take `Core`'s latest view.
    pub(super) fn wake(&self) -> impl Fn() + Clone + Send + Sync + 'static {
        self.waker(false)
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
            s.take_view(Arc::new(view));
            s.sync_pdf();
        });
    }

    fn wake_taking(&mut self, tx: &mut Tx, always_swap: bool, take: impl FnOnce(&mut State)) {
        let before = std::mem::discriminant(&self.view.status);
        let modals = self.modal_kinds();
        let lists = (self.browser_list_id(), self.pins_list_id());
        let document = self.document_stage();
        let gifs_id = self.gif_list_id();
        let bodies = (self.group_list_id(), self.full_profile_body_id());
        let before_view = self.view.clone();
        let pane_before = pane_content(&self.view);
        let menu_body = self.control_popover_body();
        let fold_seq = self.folds.seq();
        let held = self.hold.rows.clone();
        let side_held = self.side_held();
        take(self);
        self.recheck_top(tx);
        self.announce_emoji_picture(&before_view, tx);
        self.answer_rows_asked(tx);
        // Also with no window to draw: what was sent must not come back at the next launch.
        self.take_recording_outcomes(tx);
        self.announce_messages(tx);
        self.say_step(tx);
        self.announce_taken_back(&before_view, tx);
        self.announce_ac_counts(tx);
        self.say_list_count(tx);
        let placed = self.dialog_focus(tx);
        let dialog_moved = self.dialog_moved(&before_view, placed, tx);
        self.fold_sections(&before_view, &held, tx);
        self.fold_side_rows(&before_view, &side_held, tx);
        self.fold_drafts(&before_view, tx);
        let section_moved = self.section_glides(&before_view, tx);
        let chip_moved = self.chip_glides(&before_view, tx);
        let jumped = self.apply_day_scroll(tx);
        self.apply_edit_reveal(tx);
        let swapped = std::mem::discriminant(&self.view.status) != before;
        let join_swapped = self.composer_bar_changed(&before_view, tx);
        let notice_swapped = self.dm_notice_changed(&before_view, tx);
        // The channel browser, the pinned list and the large view of a text or a PDF fade from
        // loading to content (or a failure, and back), unless that lands while the surface is still appearing. A surface opening or closing is no swap:
        // closing the pins with the channel must not animate the whole commit.
        let (browser, pins) = (self.browser_list_id(), self.pins_list_id());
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
            self.saved_glide = HashSet::from([ts.clone()]);
        }
        for below in saved.iter().flat_map(|(_, below)| below) {
            // The rows below stay where they are on screen (a list at its bottom stays there):
            // the toggled row grows or shrinks upwards.
            tx.keep_on_screen(below.clone());
        }
        let folded_all = match self.view.fold_all.clone() {
            Some(all) if self.folds.seq() != fold_seq => self.ease_folds(Some(&all.channel), tx),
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
            } else if came && self.at_bottom != Some(false) && !self.view.has_newer {
                // A list at its end goes to its new end. A step would let go of it when
                // something else grows in this same commit, such as a saved line.
                tx.scroll_to_bottom_instant(messages::LIST_KEY);
            } else if came {
                // This step replaces a saved toggle's hold of the rows below, so it takes the
                // saved line's height too.
                let line = saved_line_change(&saved, &self.view, &self.shown_rows);
                tx.scroll_by_f64(messages::LIST_KEY, None, Some(by + line));
            } else if self.at_bottom == Some(false) {
                // The bar going gives its room back. A list at its end stays there by itself (a
                // step would let go of it). Nearer the end than the bar's height, Rune has
                // already clamped the list to its new end by the rest.
                let step = by.min(self.list_from_end);
                tx.scroll_by_f64(messages::LIST_KEY, None, Some(-step));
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
            || section_moved
            || chip_moved
            || gifs_swapped
            || saved.is_some()
            || self.snippet_moved(&before_view)
            || texts_moved
        {
            tx.animated();
        }
    }

    /// A row that goes out of or comes into sight folds, unless the data is only now loading; a
    /// section collapsed or expanded folds those it hides or shows, and turns its caret with
    /// them. `held` is the hold before this view.
    fn fold_sections(&mut self, before: &ViewState, held: &HashMap<String, String>, tx: &mut Tx) {
        let after = self.view.clone();
        self.drop_gone();
        if std::ptr::eq(before, &*after) || before.team_id != after.team_id || Motion::reduced() {
            return;
        }
        let loaded = before.status != Status::Loading && after.status != Status::Loading;
        for b in &before.sections {
            let id = self.drawn_as(&b.id).to_string();
            let mut sections = after.sections.iter();
            let Some(a) = sections.find(|a| self.drawn_as(&a.id) == id) else {
                continue;
            };
            let turned = a.collapsed != b.collapsed;
            if turned {
                self.fold_flips(&id, tx);
            }
            if turned || loaded {
                let was: HashMap<&str, bool> = b
                    .rows
                    .iter()
                    .map(|r| {
                        let drawn = !r.out_of_sight || held.contains_key(&r.id);
                        (r.id.as_str(), drawn)
                    })
                    .collect();
                for r in &a.rows {
                    let now = self.row_drawn(r);
                    if was.get(r.id.as_str()).is_some_and(|d| *d != now) {
                        self.fold_flips(&row_fold(&id, &r.id), tx);
                    }
                }
            }
        }
        if loaded {
            self.fold_gone_or_new(before, held, tx);
        }
    }

    /// Takes the latest published view from `Core`.
    pub fn refresh(&mut self) {
        for i in 0..self.workspaces.len() {
            let view = self.workspaces[i].core.view();
            self.take_view_at(i, view);
            let w = &self.workspaces[i];
            w.media.refresh(&w.core);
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

    /// The `LoadMedia` keys the UI sent, in order, since [`State::record_commands`].
    #[cfg(feature = "test-support")]
    pub fn media_requests(&self) -> Vec<MediaKey> {
        self.media_sent.borrow().clone().unwrap_or_default()
    }

    /// Every key the UI asked core for has a decoded handle. For tests.
    #[cfg(feature = "test-support")]
    pub fn all_requested_images_decoded(&self) -> bool {
        self.media_requests()
            .iter()
            .all(|k| self.media.size_of(k).is_some())
    }

    /// The decoded size of `key`'s image; `None` while loading, failed or evicted. Asks for it.
    #[cfg(feature = "test-support")]
    pub fn image_size(&self, key: &MediaKey) -> Option<[u32; 2]> {
        self.image(key)?.size()
    }

    /// The decoded size `key`'s handle holds now; asks for nothing. For tests.
    #[cfg(feature = "test-support")]
    pub fn image_held_size(&self, key: &MediaKey) -> Option<[u32; 2]> {
        self.media.size_of(key)
    }

    /// How many image handles are kept, and how many keys failed. For tests.
    #[cfg(feature = "test-support")]
    pub fn image_counts(&self) -> (usize, usize) {
        (self.media.handles(), self.media.failed())
    }

    /// Changes the decoded-size budget handles are evicted over. For tests.
    #[cfg(feature = "test-support")]
    pub fn set_image_budget(&mut self, bytes: usize) {
        self.media.set_budget(bytes);
    }

    /// The team ids of the workspaces, in order, and the index of the active one. For tests.
    #[cfg(feature = "test-support")]
    pub fn workspace_teams(&self) -> (Vec<String>, usize) {
        let teams = self.workspaces.iter().map(|w| w.view.team_id.clone());
        (teams.collect(), self.active)
    }

    /// As [`State::image_size`] for workspace `team`'s images, drawn or not. For tests.
    #[cfg(feature = "test-support")]
    pub fn image_size_in(&self, team: &str, key: &MediaKey) -> Option<[u32; 2]> {
        let i = self
            .workspaces
            .iter()
            .position(|w| w.view.team_id == team)?;
        self.image_in(i, key, 0.0)?.size()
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
