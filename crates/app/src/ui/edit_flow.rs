//! The edit, delete and modal flow.

use super::format_strip::Field;
use super::richtext_edit::{doc_from_edit, edit_from_doc};
use super::richtext_words::Opened;
use super::{Editing, Pane, Slot, State, WinUi, emoji_picker::Target, modal};
use rune::{TextEdit, Tx};
use slack_core::{Command, Doc, KeptEdit, MessageRow, ViewState};
use std::sync::Arc;

/// Whether an edit of `pane` is kept as one of the thread pane: core knows those two.
fn kept_in_thread(slot: Slot) -> bool {
    match slot {
        Slot::Channel => false,
        Slot::Thread | Slot::Card(_) => true,
    }
}

/// The pane the box of `edit` was open in.
fn in_slot(edit: &KeptEdit) -> Slot {
    match edit.in_thread {
        true => Slot::Thread,
        false => Slot::Channel,
    }
}

/// The field a dialog or the search menu was opened from, to give the focus back on close.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Return {
    Composer(Pane),
    /// The open message edit's box.
    Edit,
    /// New message's To field. Its body is the composer of [`Slot::Channel`].
    To,
}

impl WinUi {
    /// Closes this window's open box: what is to be parked of it, and under which key.
    pub(super) fn take_edit(&mut self, reopen: bool) -> Option<((String, Slot, String), Editing)> {
        let mut e = self.editing.take()?;
        if self.open.edit_within == Some(Field::Edit) {
            self.open.edit_within = None;
        }
        // Left open, it would write into the box of another message.
        self.link_dialog.take_if(|d| d.field == Field::Edit);
        if e.untouched.as_ref() == Some(&doc_from_edit(&e.edit)) {
            return None;
        }
        e.edit.focused = false;
        e.reopen = reopen;
        // Another box of the message may be kept meanwhile.
        e.kept = None;
        Some(((e.channel.clone(), e.pane.slot, e.ts.clone()), e))
    }
}

impl State {
    /// Edits message `ts` of `pane` in place if it is yours and sent. Brings its row into view.
    pub(super) fn start_edit(&mut self, pane: Pane, ts: &str, tx: &mut Tx) {
        if !self.messages_change(pane) {
            return;
        }
        // A message that cannot be edited here (Block Kit) changes nothing, focus included.
        let Some(doc) = self.message_in(pane, ts).and_then(|m| m.edit_doc.clone()) else {
            return;
        };
        self.menu = None;
        self.conv_ui_mut(pane).msg_focus = None;
        self.open_edit(pane, ts, doc, true);
        self.reveal_edit(pane, ts, tx);
    }

    /// The edit box of message `ts`, whose document is `doc`: the parked one, else with what
    /// an earlier run or a refused edit of it typed, else `doc`. A box open before is parked.
    fn open_edit(&mut self, pane: Pane, ts: &str, doc: Doc, focused: bool) {
        self.park_edit(false);
        let Some(at) = self.pane_info(pane).map(|p| p.channel.to_string()) else {
            return;
        };
        // The list ends as an edit box needs it (`messages::list_end`).
        self.conv_ui_mut(pane).saved_glide.clear();
        self.conv_ui_mut(pane).pane_turned = false;
        if let Some(mut e) = (self.parked_edits).remove(&(at.clone(), pane.slot, ts.to_string())) {
            e.pane = pane;
            e.edit.focused = focused;
            self.editing = Some(e);
            return;
        }
        let restored = self.restored_edits.as_mut().and_then(|all| {
            let i = (all.iter()).position(|(k, _)| {
                k.channel == at && k.ts == ts && k.in_thread == kept_in_thread(pane.slot)
            });
            i.map(|i| all.remove(i).0.doc)
        });
        let kept = self.kept_edit(pane, ts);
        let channel = self.pane_channel(pane);
        let confirmed =
            kept.is_none() && channel.is_some_and(|c| !self.view.edit_unconfirmed(c, ts));
        let source = kept.unwrap_or_else(|| doc.clone());
        let mut edit = edit_from_doc(&source, &self.view.pill_names);
        let untouched = confirmed.then(|| doc_from_edit(&edit));
        let opened = Opened::of(&edit);
        if let Some(doc) = &restored {
            edit = edit_from_doc(doc, &self.view.pill_names);
        }
        edit.focused = focused;
        self.editing = Some(Editing {
            channel: at,
            pane,
            ts: ts.to_string(),
            untouched,
            source,
            opened,
            edit,
            reopen: false,
            // Forgotten when the message says the same by now.
            kept: restored,
        });
    }

    /// The open edit has the focus, in its field or on a control of its box. A box that came
    /// back without it is not being typed in. One that something covers is not either: Rune
    /// leaves its flags as it takes the box down.
    pub(super) fn edit_focused(&self) -> bool {
        (self.editing.as_ref()).is_some_and(|e| {
            let drawn = match e.pane.slot {
                Slot::Channel => self.channel_drawn(),
                Slot::Thread => self.view.thread.is_some(),
                // Its edit is parked as the card goes.
                Slot::Card(_) => true,
            };
            drawn && (e.edit.focused || self.conv_ui(e.pane).edit_within == Some(Field::Edit))
        })
    }

    /// Closes the open box and keeps it, unless its text did not change. `reopen`: it comes
    /// back with its row, else only when its edit is started again.
    pub(super) fn park_edit(&mut self, reopen: bool) {
        if let Some((key, e)) = self.take_edit(reopen) {
            self.parked_edits.insert(key, e);
        }
    }

    /// Core keeps the open edit for the next start, unless it is as it opened.
    pub(super) fn keep_open_edit(&mut self) {
        let Some(e) = &mut self.editing else {
            return;
        };
        let doc = doc_from_edit(&e.edit);
        let doc = (e.untouched.as_ref() != Some(&doc)).then_some(doc);
        if e.kept == doc {
            return;
        }
        e.kept = doc.clone();
        let (channel, ts, pane) = (e.channel.clone(), e.ts.clone(), e.pane);
        let keep = match doc {
            Some(doc) => Command::KeepEdit {
                channel,
                ts,
                in_thread: kept_in_thread(pane.slot),
                doc: Some(doc),
            },
            None => self.keep_without(channel, ts, pane),
        };
        self.command(keep);
    }

    /// What core keeps of message `ts` once the box of `pane` has nothing to keep: the edit
    /// parked for the other pane's row, else nothing.
    fn keep_without(&self, channel: String, ts: String, pane: Pane) -> Command {
        let other = match pane.slot {
            Slot::Channel | Slot::Card(_) => Slot::Thread,
            Slot::Thread => Slot::Channel,
        };
        let parked = self.parked_edits.get(&(channel.clone(), other, ts.clone()));
        let slot = if parked.is_some() { other } else { pane.slot };
        Command::KeepEdit {
            channel,
            ts,
            in_thread: kept_in_thread(slot),
            doc: parked.map(|e| doc_from_edit(&e.edit)),
        }
    }

    /// The user is done with edits of message `ts`: no box of it comes back, now or at the next
    /// start.
    fn forget_edit(&mut self, channel: String, ts: String) {
        (self.parked_edits).retain(|(c, _, t), _| *c != channel || *t != ts);
        if let Some(all) = &mut self.restored_edits {
            all.retain(|(k, _)| k.channel != channel || k.ts != ts);
        }
        self.command(Command::KeepEdit {
            channel,
            ts,
            in_thread: false,
            doc: None,
        });
    }

    /// Takes the edits an earlier run left, once. The last one typed in of each channel opens
    /// with its row.
    pub(super) fn take_restored_edits(&mut self) {
        if self.restored_edits.is_some() || self.view.kept_edits.is_empty() {
            return;
        }
        let mut all: Vec<(KeptEdit, bool)> = Vec::new();
        for k in self.view.kept_edits.iter() {
            let first = all.iter().all(|(other, _)| other.channel != k.channel);
            all.push((k.clone(), first));
        }
        self.restored_edits = Some(all);
    }

    /// Reopens a parked or restored box whose row is in the view and was not in `before`: in the
    /// commit that brings the row, without the focus and without a scroll.
    pub(super) fn reopen_parked_edit(&mut self, before: &ViewState) {
        if self.editing.is_some() {
            return;
        }
        let back =
            |(key, e): &(&(String, Slot, String), &Editing)| e.reopen && self.row_came(before, key);
        let key = self.parked_edits.iter().find(back).map(|(k, _)| k.clone());
        if let Some(mut e) = key.and_then(|k| self.parked_edits.remove(&k)) {
            // Left in any window, it is this one's now.
            e.pane = self.pane(e.pane.slot);
            self.open.saved_glide.clear();
            self.open.pane_turned = false;
            self.editing = Some(e);
            return;
        }
        let restored = self.restored_edits.iter().flatten();
        let mut keys = restored
            .filter(|(_, reopen)| *reopen)
            .map(|(k, _)| (k.channel.clone(), in_slot(k), k.ts.clone()));
        let key = keys.find(|key| self.row_came(before, key));
        if let Some((pane, ts)) = key.map(|(_, slot, ts)| (self.pane(slot), ts))
            && let Some(doc) = self.message_in(pane, &ts).and_then(|m| m.edit_doc.clone())
        {
            self.open_edit(pane, &ts, doc, false);
        }
    }

    /// The editable row of `key` is in the view and was not in `before`.
    fn row_came(&self, before: &ViewState, (channel, slot, ts): &(String, Slot, String)) -> bool {
        let has = |v: &ViewState| {
            self.slot_info(v, *slot).is_some_and(|p| {
                let row = |m: &Arc<MessageRow>| m.ts == *ts && m.edit_doc.is_some();
                p.channel == channel && p.rows.iter().any(row)
            })
        };
        has(&self.view) && !has(before)
    }

    /// `doc` as an edit field holds it.
    fn as_held(&self, doc: &Doc) -> Doc {
        doc_from_edit(&edit_from_doc(doc, &self.view.pill_names))
    }

    fn kept_edit(&self, pane: Pane, ts: &str) -> Option<Doc> {
        let channel = self.pane_channel(pane)?;
        Some(self.view.failed_edit(channel, ts)?.doc.clone())
    }

    /// The user is done with what a refused edit of `ts` typed: core forgets it.
    fn drop_kept_edit(&mut self, pane: Pane, ts: &str) {
        if self.kept_edit(pane, ts).is_some()
            && let Some(channel) = self.pane_channel(pane).map(str::to_string)
        {
            let ts = ts.to_string();
            self.command(Command::DropFailedEdit { channel, ts });
        }
    }

    /// Edits newly refused (#93). The one of a message still on screen reopens its box,
    /// unless another edit is open; it takes the focus only from an empty composer it was
    /// left in. Anything else waits for the next edit of its message.
    pub(super) fn take_failed_edits(&mut self) {
        let view = self.view.clone();
        let seen = self.failed_edit_seen;
        for f in view.failed_edits.iter().filter(|f| f.seq > seen) {
            self.failed_edit_seen = self.failed_edit_seen.max(f.seq);
            let from = self.saved_edit_panes.get(&f.ts).copied();
            let from = from.unwrap_or(Pane::CHANNEL);
            // A card's thread need not be of the open conversation.
            if !from.is_card() && view.selected.as_ref() != Some(&f.channel) {
                continue;
            }
            // Edited again before the answer: the box keeps what it holds.
            if self.editing.as_ref().is_some_and(|e| e.ts == f.ts) {
                continue;
            }
            // It opens in the window that saved it, or in the main one when that is gone.
            let gone = || self.win_ui(from.win).id != from.win;
            if from.win != self.win.id && !(self.in_main() && gone()) {
                continue;
            }
            let pane = self.pane(from.slot);
            let Some(doc) = self
                .message_in(pane, &f.ts)
                .and_then(|m| m.edit_doc.clone())
            else {
                continue;
            };
            // A hidden workspace opens nothing.
            if self.taking_hidden {
                continue;
            }
            let covered = match pane.slot {
                Slot::Channel => self.view_shown() || self.pane_full(),
                Slot::Thread => self.view_shown(),
                Slot::Card(_) => self.pane_channel(pane) != Some(f.channel.as_str()),
            };
            if self.editing.is_some() || self.confirm_delete.is_some() || covered {
                continue;
            }
            let composer = self.pane_info(pane).map(|p| p.id);
            let idle = composer.as_ref().is_some_and(|id| {
                (self.composers.get(id)).is_some_and(|c| c.focused && c.text.is_empty())
            }) && !self.overlay_open()
                && self.new_msg.is_none();
            if idle && let Some(id) = &composer {
                self.composer_mut(id).focused = false;
                self.open.edit_reveal = Some((pane, f.ts.clone()));
            }
            self.open_edit(pane, &f.ts, doc, idle);
        }
    }

    /// Brings an edit box that got the focus back unasked into view.
    pub(super) fn apply_edit_reveal(&mut self, tx: &mut Tx) {
        if let Some((pane, ts)) = self.open.edit_reveal.take() {
            self.reveal_edit(pane, &ts, tx);
        }
    }

    /// Brings the row being edited fully into view. A list at its bottom stays pinned, so the
    /// growing box pushes the rows above it up (a reveal would release the pin and leave the
    /// box's end behind the composer): only a row out of sight is revealed, centred. Any other
    /// list follows the row as it grows.
    pub(super) fn reveal_edit(&mut self, pane: Pane, ts: &str, tx: &mut Tx) {
        let key = format!("{}{ts}", pane.prefix());
        let pinned = match pane.slot {
            Slot::Channel => self.conv_ui(pane).at_bottom,
            Slot::Thread => self.thread_at_bottom(pane),
            Slot::Card(_) => None,
        } == Some(true);
        match self.pane_info(pane) {
            Some(p) if pinned => tx.scroll_center_unless_visible_in(p.list_key, key),
            _ => tx.scroll_into_view(key),
        }
    }

    /// Up in an empty composer: edits your newest editable message there. False when there is
    /// none, or it is not among the rows shown.
    pub(super) fn edit_last_own(&mut self, pane: Pane, tx: &mut Tx) -> bool {
        let ts = self
            .pane_info(pane)
            .and_then(|p| p.last_own_ts.map(str::to_string));
        ts.is_some_and(|ts| {
            self.start_edit(pane, &ts, tx);
            self.editing.as_ref().is_some_and(|e| e.ts == ts)
        })
    }

    /// Closes the edit box; its row keeps easing its height until the next channel.
    fn close_edit(&mut self, pane: Pane) {
        let closed = self.editing.take().map(|e| e.ts);
        let ui = self.conv_ui_mut(pane);
        ui.edit_glide = closed;
        if ui.edit_within == Some(Field::Edit) {
            ui.edit_within = None;
        }
        ui.saved_glide.clear();
        ui.pane_turned = false;
    }

    /// Enter or Save in the edit field. Blank text asks to delete the message (D16); text that
    /// did not change sends nothing; a dropped unsupported pill refuses the save.
    pub(super) fn save_edit(&mut self, tx: &mut Tx) {
        let Some(e) = &self.editing else {
            return;
        };
        // The box knows its conversation: a card's is not the open one.
        let channel = e.channel.clone();
        // Enter bypasses the disabled button.
        if e.lost_pill() {
            return;
        }
        let pane = e.pane;
        let doc = doc_from_edit(&e.edit);
        if doc.is_empty() {
            let ts = e.ts.clone();
            self.ask_delete(pane, channel, ts, tx);
            return;
        }
        let ts = e.ts.clone();
        // Nothing to send: the box is as it opened on confirmed text (the row may say an
        // edit from elsewhere by now), or the row says this and Slack has confirmed it.
        let untouched = e.untouched.as_ref() == Some(&doc);
        let row = self.message_in(pane, &ts).and_then(|m| m.edit_doc.as_ref());
        let unchanged = untouched
            || !self.view.edit_unconfirmed(&channel, &ts)
                && row.is_some_and(|d| self.as_held(d) == doc);
        if !unchanged {
            let doc = super::emoticons::edited(self.settings.emoticons, &e.source, doc);
            let doc = doc.with_code_attrs_of(&e.source);
            self.saved_edit_panes.insert(ts.clone(), pane);
            self.command(Command::EditDoc {
                conversation: channel.clone(),
                ts: ts.clone(),
                doc,
            });
        } else {
            self.drop_kept_edit(pane, &ts);
        }
        self.close_edit(pane);
        // Parked for the other pane's row, an older text would come back over this one.
        self.forget_edit(channel, ts.clone());
        self.focus_composer(pane);
        self.focus_card_row(pane, &ts);
    }

    pub(super) fn cancel_edit(&mut self) {
        let pane = self
            .editing
            .as_ref()
            .map_or(self.pane(Slot::Channel), |e| e.pane);
        if let Some((channel, ts)) =
            (self.editing.as_ref()).map(|e| (e.channel.clone(), e.ts.clone()))
        {
            self.drop_kept_edit(pane, &ts);
            let keep = self.keep_without(channel, ts, pane);
            self.command(keep);
        }
        let ts = self.editing.as_ref().map(|e| e.ts.clone());
        self.close_edit(pane);
        self.focus_composer(pane);
        if let Some(ts) = ts {
            self.focus_card_row(pane, &ts);
        }
    }

    /// Starts a top-level modal (Cmd+K, Cmd+,): `None` over another modal or the sign-in screen.
    /// Otherwise closes the menu and picker, drops the field focus and returns the field that
    /// had it, to give it back on close.
    pub(super) fn begin_modal(&mut self) -> Option<Return> {
        self.begin_modal_unless(self.modal_open())
    }

    /// As [`State::begin_modal`], but the details modal may be open: the edit forms stack on it.
    pub(super) fn begin_stacked_modal(&mut self) -> Option<Return> {
        self.begin_modal_unless(self.stacked_modal_open())
    }

    pub(super) fn begin_modal_unless(&mut self, blocked: bool) -> Option<Return> {
        if self.shows_signin() || blocked {
            return None;
        }
        self.drop_app_popups();
        self.menu = None;
        self.picker = None;
        self.open.msg_focus = None;
        // A search menu open under it has nothing to come back to.
        self.menu_closed();
        let card = self.in_card_box();
        let thread_focused = self
            .composer_of(self.pane(Slot::Thread))
            .is_some_and(|c| c.focused);
        for c in self.composers.values_mut() {
            c.focused = false;
        }
        let to_focused = self.new_msg.as_ref().is_some_and(|n| n.to_focused());
        if let Some(n) = &mut self.new_msg {
            n.blur();
        }
        let editor = self.editing.as_mut().map(|e| &mut e.edit.focused);
        Some(if editor.is_some_and(std::mem::take) {
            Return::Edit
        } else if to_focused {
            Return::To
        } else if let Some(card) = card {
            Return::Composer(card)
        } else if thread_focused {
            Return::Composer(self.pane(Slot::Thread))
        } else {
            Return::Composer(self.pane(Slot::Channel))
        })
    }

    /// A modal closed: the field it came from gets the focus back, unless a pane view covers
    /// the conversation (its fields are hidden; a card's box is the view's own) or another
    /// modal is still open below it.
    pub(super) fn restore_focus(&mut self, to: Return) {
        // A covering profile has no field to stand in.
        // The list over the messages keeps the focus as a modal does.
        if self.modal_open() || self.list_over.is_some() {
            return;
        }
        if let Return::Composer(pane) = to
            && self.has_box(pane)
            && !self.pane_full()
        {
            return self.focus_composer(pane);
        }
        if to == Return::Edit
            && !self.pane_full()
            && let Some(e) = self.editing.as_mut().filter(|e| e.pane.is_card())
        {
            e.edit.focused = true;
            let row = (e.pane, e.ts.clone());
            self.open.edit_reveal = Some(row);
            self.open.msg_focus = None;
            return;
        }
        if self.view_shown() || (self.pane_full() && !self.thread_full()) {
            return;
        }
        // A covering thread hides the channel side: the thread's own field stands in, the box
        // of an edit open there before the reply field.
        let in_thread = self.editing.as_ref().is_some_and(|e| e.pane.is_thread());
        let on_thread =
            to == Return::Composer(self.pane(Slot::Thread)) || (to == Return::Edit && in_thread);
        let to = match self.thread_full() && !on_thread {
            true if in_thread => Return::Edit,
            true => Return::Composer(self.pane(Slot::Thread)),
            false => to,
        };
        let pane = match to {
            Return::Composer(pane) => pane,
            Return::To => {
                if let Some(n) = &mut self.new_msg {
                    n.focus_to();
                    self.open.msg_focus = None;
                    return;
                }
                self.pane(Slot::Channel)
            }
            Return::Edit => {
                if let Some(e) = &mut self.editing {
                    e.edit.focused = true;
                    // Scrolled out of view, the box is not drawn and cannot take the focus.
                    let row = (e.pane, e.ts.clone());
                    self.open.edit_reveal = Some(row);
                    self.open.msg_focus = None;
                    return;
                }
                // The edit is gone.
                self.pane(Slot::Channel)
            }
        };
        self.focus_composer(pane);
    }

    /// The composer of `pane` is in use: its text field has the focus, the focus is on
    /// another control inside its box, or a popup it opened (emoji picker, attach or schedule
    /// menu) is open. The one rule for every control that dims while the composer is not in use.
    pub(super) fn composer_active(&self, pane: Pane, edit: &TextEdit) -> bool {
        let prefix = format!("{}composer-", pane.prefix());
        edit.focused
            || self.conv_ui(pane).composer_within == Some(pane)
            || self
                .picker
                .as_ref()
                .is_some_and(|p| p.target == Target::Composer(pane))
            || self
                .menu
                .as_ref()
                .and_then(|m| m.anchor_key())
                .is_some_and(|k| k.starts_with(&prefix))
    }

    /// The edit box `field` is in use: its text field or a control in its box has the focus, or
    /// its emoji picker or a menu from it is open. Its strip dims otherwise.
    pub(super) fn edit_active(&self, pane: Pane, field: &Field, edit: &TextEdit) -> bool {
        let prefix = super::format_strip::scope(pane, field);
        edit.focused
            || self.conv_ui(pane).edit_within.as_ref() == Some(field)
            || self
                .picker
                .as_ref()
                .is_some_and(|p| p.target == Target::Field(field.clone(), pane))
            || self
                .menu
                .as_ref()
                .and_then(|m| m.anchor_key())
                .is_some_and(|k| k.starts_with(prefix))
    }

    /// The focus entered or left the edit box `field`.
    pub(super) fn edit_within_changed(&mut self, pane: Pane, field: &Field, within: bool) {
        if within {
            self.conv_ui_mut(pane).edit_within = Some(field.clone());
        } else if self.conv_ui(pane).edit_within.as_ref() == Some(field) {
            self.conv_ui_mut(pane).edit_within = None;
        }
    }

    /// The focus entered or left the composer box of `pane`. Keyed by pane, not composer: the box
    /// keeps its node path when the channel or thread changes, so a keyboard switch fires no event
    /// and a per-composer id would go stale.
    pub(super) fn composer_within_changed(&mut self, pane: Pane, within: bool) {
        if within {
            self.conv_ui_mut(pane).composer_within = Some(pane);
        } else if self.conv_ui(pane).composer_within == Some(pane) {
            self.conv_ui_mut(pane).composer_within = None;
        }
    }

    /// Focuses the composer under `pane`'s list.
    pub(super) fn focus_composer(&mut self, pane: Pane) {
        self.conv_ui_mut(pane).msg_focus = None;
        // The New message pane covers the channel's composer: it takes the focus.
        if let (Slot::Channel, Some(n)) = (pane.slot, &mut self.new_msg) {
            n.text.focused = true;
            return;
        }
        // A card with no box: its first row takes the focus.
        if pane.is_card() && !self.has_box(pane) {
            let root = self.pane_info(pane).and_then(|p| p.thread_ts);
            if let Some(root) = root.map(str::to_string) {
                self.focus_card_row(pane, &root);
            }
            return;
        }
        // Hidden under the "Files and links" tab: nothing typed reaches it.
        let tabbed = pane.is_channel() && self.files_tab(pane);
        if tabbed {
            return;
        }
        if self.composer_bar(pane).is_some() {
            return self.ask_bar(pane);
        }
        if let Some(p) = self.pane_info(pane) {
            let id = p.id;
            self.composer_mut(&id).focused = true;
        }
    }

    /// Opens the delete confirm, with Delete focused so Enter confirms.
    pub(super) fn ask_delete(&mut self, pane: Pane, channel: String, ts: String, tx: &mut Tx) {
        if !self.messages_change(pane) {
            return;
        }
        self.menu = None;
        self.conv_ui_mut(pane).msg_focus = None;
        self.confirm_delete = Some((pane, channel, ts));
        tx.focus(modal::DELETE_KEY, true);
    }

    pub(super) fn delete_confirmed(&mut self) {
        if let Some((pane, channel, ts)) = self.confirm_delete.take() {
            if self.editing.as_ref().is_some_and(|e| e.ts == ts) {
                self.editing = None;
            }
            self.forget_edit(channel.clone(), ts.clone());
            self.command(Command::Delete { channel, ts });
            self.focus_composer(pane);
        }
    }

    /// Closes the delete confirm; an edit it came from stays open.
    pub(super) fn cancel_delete(&mut self, tx: &mut Tx) {
        let Some((pane, _, ts)) = self.confirm_delete.take() else {
            return;
        };
        if let Some(e) = &mut self.editing {
            e.edit.focused = true;
        } else if self.composer_bar(pane).is_some() {
            // A bar stands where the box was.
            self.focus_message(pane, &ts, tx);
        } else {
            self.focus_composer(pane);
        }
    }
}
