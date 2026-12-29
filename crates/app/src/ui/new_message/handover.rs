//! What the New message pane hands to the conversation it opened, or gets back.

use super::super::{Slot, State, richtext_edit};
use super::NewMessage;
use slack_core::{Command, Doc, SlashOpen, ViewState, merge_restore_doc};

impl State {
    /// `view` names someone else than who wrote the text that was moved here: it goes.
    pub(in crate::ui) fn drop_typed_by_another(&mut self, view: &ViewState) {
        let (Some(writer), Some(me)) = (&self.typed_by, &view.self_id) else {
            return;
        };
        if writer == me {
            return;
        }
        self.typed_by = None;
        self.new_msg_stash = None;
        self.snippet = Default::default();
        if self.new_msg.take().is_some() {
            self.report_seen(self.pane(Slot::Channel));
            if self.browser.is_none() {
                self.focus_composer(self.pane(Slot::Channel));
            }
        }
    }

    /// Core ended the pane's Send. Sent: the pane goes; returns the conversation and what was
    /// typed since, for its composer ([`State::append_typed`]). Not sent: the pane stays, what
    /// was sent back before what was typed since.
    pub(in crate::ui) fn new_message_taken(&mut self, view: &ViewState) -> Option<(String, Doc)> {
        let o = view.new_message.as_ref()?;
        if o.seq <= self.new_msg_seq {
            return None;
        }
        self.new_msg_seq = o.seq;
        let Some(id) = &o.opened else {
            let ws = &mut self.win;
            for n in ws.new_msg.iter_mut().chain(&mut ws.new_msg_stash) {
                if let Some(sent) = n.sent.take() {
                    n.held |= o.refused;
                    let typed = richtext_edit::doc_from_edit(&n.text);
                    let all = merge_restore_doc(&sent, &typed);
                    let focused = n.text.focused;
                    n.text = richtext_edit::edit_from_doc(&all, &view.pill_names);
                    n.text.focused = focused;
                }
            }
            return None;
        };
        let open = self.new_msg.take_if(|n| n.sent.is_some());
        let was_open = open.is_some();
        let n = open.or_else(|| self.new_msg_stash.take())?;
        // A conversation that was open already gets the focus back here.
        if was_open && view.selected == self.view.selected {
            self.composer_with(id, view).focused = true;
        }
        let typed = richtext_edit::doc_from_edit(&n.text);
        (!typed.is_empty()).then(|| (id.clone(), typed))
    }

    /// A command from the pane opened its conversation: the pane goes, its files move there.
    /// Returns the conversation and the text left in the pane, for its composer.
    pub(in crate::ui) fn new_message_left(&mut self, view: &ViewState) -> Option<(String, Doc)> {
        let asked = view.slash_open.as_ref()?;
        let SlashOpen::LeavePane(to) = &asked.open else {
            return None;
        };
        if asked.seq == self.slash_seq {
            return None;
        }
        // One whose Send waits as well is set aside, as when anything else opens.
        let n = self.new_msg.take_if(|n| n.sent.is_none())?;
        self.slash_seq = asked.seq;
        self.command(Command::LeaveNewMessage { to: to.clone() });
        if view.selected == self.view.selected {
            self.report_seen(self.pane(Slot::Channel));
            if self.browser.is_none() {
                self.composer_with(to, view).focused = true;
            }
        }
        let typed = richtext_edit::doc_from_edit(&n.text);
        (!typed.is_empty()).then(|| (to.clone(), typed))
    }

    /// What was typed in the pane while its Send waited goes after what composer `id` holds,
    /// what core handed back to it included.
    pub(in crate::ui) fn append_typed(&mut self, id: &str, typed: &Doc, view: &ViewState) {
        let e = self.composer_with(id, view);
        let all = merge_restore_doc(&richtext_edit::doc_from_edit(e), typed);
        let focused = e.focused;
        *e = richtext_edit::edit_from_doc(&all, &view.pill_names);
        e.focused = focused;
        self.draft_edited(id);
    }

    /// Text core gave back to the New message pane: into its box, or into a pane set aside for
    /// the next time it opens.
    pub(in crate::ui) fn merge_new_message(&mut self, restored: &Doc, view: &ViewState) {
        let n = match &mut self.new_msg {
            Some(n) => n,
            None => self.new_msg_stash.get_or_insert_with(NewMessage::empty),
        };
        let own = richtext_edit::doc_from_edit(&n.text);
        let focused = n.text.focused;
        n.text = richtext_edit::edit_from_doc(&merge_restore_doc(&own, restored), &view.pill_names);
        n.text.focused = focused;
    }
}
