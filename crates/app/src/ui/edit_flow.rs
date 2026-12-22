//! The edit, delete and modal flow.

use super::format_strip::Field;
use super::richtext_edit::{doc_from_edit, edit_from_doc, lost_pill, stray_labels};
use super::{Editing, Pane, State, emoji_picker::Target, modal, pane_info};
use rune::{TextEdit, Tx};
use slack_core::Command;

impl State {
    /// Edits message `ts` of `pane` in place if it is yours and sent. Brings its row into view.
    pub(super) fn start_edit(&mut self, pane: Pane, ts: &str, tx: &mut Tx) {
        // A message that cannot be edited here (Block Kit) changes nothing, focus included.
        let Some(doc) = self.message_in(pane, ts).and_then(|m| m.edit_doc.clone()) else {
            return;
        };
        self.menu = None;
        self.msg_focus = None;
        let mut edit = edit_from_doc(&doc, &self.view.pill_names);
        edit.focused = true;
        // The list ends as an edit box needs it (`messages::list_end`).
        self.saved_glide = None;
        self.editing = Some(Editing {
            pane,
            ts: ts.to_string(),
            // As the field holds it, so a save with no change compares equal.
            original: doc_from_edit(&edit),
            source: doc,
            strays: stray_labels(&edit),
            edit,
        });
        self.reveal_edit(pane, ts, tx);
    }

    /// Brings the row being edited fully into view. A list at its bottom stays pinned, so the
    /// growing box pushes the rows above it up (a reveal would release the pin and leave the
    /// box's end behind the composer): only a row out of sight is revealed, centred. Any other
    /// list follows the row as it grows.
    pub(super) fn reveal_edit(&mut self, pane: Pane, ts: &str, tx: &mut Tx) {
        let key = format!("{}{ts}", pane.prefix());
        let pinned = match pane {
            Pane::Channel => self.at_bottom,
            Pane::Thread => self.thread_at_bottom(),
        } == Some(true);
        match pane_info(&self.view, pane) {
            Some(p) if pinned => tx.scroll_center_unless_visible_in(p.list_key, key),
            _ => tx.scroll_into_view(key),
        }
    }

    /// Up in an empty composer: edits your newest editable message there. False when there is
    /// none, or it is not among the rows shown.
    pub(super) fn edit_last_own(&mut self, pane: Pane, tx: &mut Tx) -> bool {
        let ts = pane_info(&self.view, pane).and_then(|p| p.last_own_ts.map(str::to_string));
        ts.is_some_and(|ts| {
            self.start_edit(pane, &ts, tx);
            self.editing.as_ref().is_some_and(|e| e.ts == ts)
        })
    }

    /// Closes the edit box; its row keeps easing its height until the next channel.
    fn close_edit(&mut self) {
        self.edit_glide = self.editing.take().map(|e| e.ts);
        self.saved_glide = None;
    }

    /// Enter or Save in the edit field. Blank text asks to delete the message (D16); text that
    /// did not change sends nothing; a dropped unsupported pill refuses the save.
    pub(super) fn save_edit(&mut self, tx: &mut Tx) {
        let (Some(channel), Some(e)) = (self.view.selected.clone(), &self.editing) else {
            return;
        };
        // Enter bypasses the disabled button.
        if lost_pill(&e.edit, e.strays) {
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
        if doc != e.original {
            let doc = doc.with_code_attrs_of(&e.source);
            self.command(Command::EditDoc {
                conversation: channel,
                ts,
                doc,
            });
        }
        self.close_edit();
        self.focus_composer(pane);
    }

    pub(super) fn cancel_edit(&mut self) {
        let pane = self.editing.as_ref().map_or(Pane::Channel, |e| e.pane);
        self.close_edit();
        self.focus_composer(pane);
    }

    /// Starts a top-level modal (Cmd+K, Cmd+,): `None` over another modal or the sign-in screen.
    /// Otherwise closes the menu and picker, drops the composer focus and returns the pane that
    /// had it, to give it back on close.
    pub(super) fn begin_modal(&mut self) -> Option<Pane> {
        self.begin_modal_unless(self.modal_open())
    }

    /// As [`State::begin_modal`], but the details modal may be open: the edit forms stack on it.
    pub(super) fn begin_stacked_modal(&mut self) -> Option<Pane> {
        self.begin_modal_unless(self.stacked_modal_open())
    }

    fn begin_modal_unless(&mut self, blocked: bool) -> Option<Pane> {
        if self.shows_signin() || blocked {
            return None;
        }
        self.menu = None;
        self.picker = None;
        self.msg_focus = None;
        // A search menu open under it has nothing to come back to.
        self.menu_closed();
        let thread_focused = pane_info(&self.view, Pane::Thread)
            .is_some_and(|p| self.composers.get(&p.id).is_some_and(|c| c.focused));
        for c in self.composers.values_mut() {
            c.focused = false;
        }
        if let Some(n) = &mut self.new_msg {
            n.blur();
        }
        Some(if thread_focused {
            Pane::Thread
        } else {
            Pane::Channel
        })
    }

    /// A modal closed: the composer it came from gets the focus back, unless a pane view covers
    /// the conversation (its composer is hidden) or another modal is still open below it.
    pub(super) fn restore_focus(&mut self, pane: Pane) {
        self.restore_focus_unless(pane, self.modal_open());
    }

    /// As [`State::restore_focus`] with the caller stating whether a modal is still open.
    pub(super) fn restore_focus_unless(&mut self, pane: Pane, modal: bool) {
        if !modal && !self.view_shown() {
            self.focus_composer(pane);
        }
    }

    /// The composer of `pane` is in use: its text field has the focus, the focus is on
    /// another control inside its box, or a popup it opened (emoji picker, attach or schedule
    /// menu) is open. The one rule for every control that dims while the composer is not in use.
    pub(super) fn composer_active(&self, pane: Pane, edit: &TextEdit) -> bool {
        let prefix = format!("{}composer-", pane.prefix());
        edit.focused
            || self.composer_within == Some(pane)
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
            || self.edit_within.as_ref() == Some(field)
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
    pub(super) fn edit_within_changed(&mut self, field: &Field, within: bool) {
        if within {
            self.edit_within = Some(field.clone());
        } else if self.edit_within.as_ref() == Some(field) {
            self.edit_within = None;
        }
    }

    /// The focus entered or left the composer box of `pane`. Keyed by pane, not composer: the box
    /// keeps its node path when the channel or thread changes, so a keyboard switch fires no event
    /// and a per-composer id would go stale.
    pub(super) fn composer_within_changed(&mut self, pane: Pane, within: bool) {
        if within {
            self.composer_within = Some(pane);
        } else if self.composer_within == Some(pane) {
            self.composer_within = None;
        }
    }

    /// Focuses the composer under `pane`'s list.
    pub(super) fn focus_composer(&mut self, pane: Pane) {
        self.msg_focus = None;
        // The New message pane covers the channel's composer: it takes the focus.
        if let (Pane::Channel, Some(n)) = (pane, &mut self.new_msg) {
            n.text.focused = true;
            return;
        }
        if let Some(p) = pane_info(&self.view, pane) {
            let id = p.id;
            self.composer_mut(&id).focused = true;
        }
    }

    /// Opens the delete confirm, with Delete focused so Enter confirms.
    pub(super) fn ask_delete(&mut self, pane: Pane, channel: String, ts: String, tx: &mut Tx) {
        self.menu = None;
        self.msg_focus = None;
        self.confirm_delete = Some((pane, channel, ts));
        tx.focus(modal::DELETE_KEY, true);
    }

    pub(super) fn delete_confirmed(&mut self) {
        if let Some((pane, channel, ts)) = self.confirm_delete.take() {
            if self.editing.as_ref().is_some_and(|e| e.ts == ts) {
                self.editing = None;
            }
            self.command(Command::Delete { channel, ts });
            self.focus_composer(pane);
        }
    }

    /// Closes the delete confirm; an edit it came from stays open.
    pub(super) fn cancel_delete(&mut self) {
        let pane = self.confirm_delete.take().map_or(Pane::Channel, |c| c.0);
        if let Some(e) = &mut self.editing {
            e.edit.focused = true;
        } else {
            self.focus_composer(pane);
        }
    }
}
