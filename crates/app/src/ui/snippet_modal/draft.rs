//! What is filled in for a snippet, by message box, in one window: each window has its own. A send
//! belongs to the draft it was made of, by number, so only that one takes its answer.

use super::super::{Pane, long_paste::Pasted, richtext_edit::doc_from_edit};
use rune::TextEdit;
use slack_core::{Doc, SNIPPET_TYPES, SnippetPhase, SnippetSend, SnippetType};
use std::collections::HashMap;
use std::collections::hash_map::Entry;

/// The last send of each composer ([`slack_core::ViewState::snippets`]).
pub(super) type Sends = HashMap<String, SnippetSend>;

/// The dialog of one window.
#[derive(Default)]
pub(in crate::ui) struct SnippetUi {
    pub(super) open: Option<Open>,
    /// By composer key ([`slack_core::composer_key`]).
    pub(super) drafts: HashMap<String, Draft>,
    /// The other drafts of a box that has one, while one of the two is being sent: they are not
    /// joined.
    pub(super) aside: Vec<(String, Draft)>,
    /// The `seq` of the last ended send handled, by composer key. The main window's only.
    pub(super) handled: HashMap<String, u64>,
}

pub(super) struct Open {
    pub(super) key: String,
    pub(super) from: Pane,
}

pub(super) struct Draft {
    pub(super) title: TextEdit,
    pub(super) kind: &'static SnippetType,
    pub(super) content: TextEdit,
    /// The box's document and text when they were copied in.
    pub(super) taken: Option<(Doc, String)>,
    /// The long paste the content came from, instead of the whole box.
    pub(super) pasted: Option<Pasted>,
    /// The number of its last send; 0 before one.
    pub(super) sent: u64,
    /// Create was pressed, and the end of that send has yet to come.
    pub(super) asked: bool,
    pub(super) error: Option<String>,
}

impl Draft {
    pub(super) fn new() -> Draft {
        Draft {
            title: TextEdit::new(""),
            kind: &SNIPPET_TYPES[0],
            content: TextEdit::new(""),
            taken: None,
            pasted: None,
            sent: 0,
            asked: false,
            error: None,
        }
    }

    fn is_blank(&self) -> bool {
        self.title.text.trim().is_empty() && self.content.text.trim().is_empty()
    }

    /// How far its own send is, in what core says of box `key`.
    pub(super) fn phase<'a>(&self, key: &str, sends: &'a Sends) -> Option<&'a SnippetPhase> {
        let own = sends
            .get(key)
            .filter(|s| self.sent > 0 && s.from == self.sent);
        own.map(|s| &s.phase)
    }

    /// It is being sent, or about to be.
    pub(super) fn sending(&self, key: &str, sends: &Sends) -> bool {
        self.asked || matches!(self.phase(key, sends), Some(SnippetPhase::Sending { .. }))
    }

    /// Takes over `other`, filled in for the same box in another window: neither text is lost.
    fn join(&mut self, other: Draft) {
        if self.is_blank() {
            *self = other;
            return;
        }
        // One title fits: its own, else the other's. Another one goes above its text.
        let mut more = vec![self.content.text.clone()];
        if self.title.text.trim().is_empty() {
            self.title = TextEdit::new(other.title.text.clone());
        } else if other.title.text != self.title.text {
            more.push(other.title.text.clone());
        }
        if other.content.text != self.content.text {
            more.push(other.content.text.clone());
        }
        more.retain(|t| !t.trim().is_empty());
        let text = more.join("\n\n");
        if text != self.content.text {
            self.content = TextEdit::new(text);
        }
    }

    /// Puts a long paste in, unless something else was written here.
    pub(super) fn take_pasted(&mut self, pasted: Pasted) {
        let own = &self.content.text;
        let copied = self.taken.as_ref().is_some_and(|(_, text)| text == own)
            || self.pasted.as_ref().is_some_and(|p| &p.text == own);
        if !(copied || own.trim().is_empty()) {
            return;
        }
        self.content = TextEdit::new(pasted.text.clone());
        self.content.set_caret(self.content.text.len());
        self.taken = None;
        self.pasted = Some(pasted);
    }

    /// Copies the text of `edit`, a message box, in, unless something else was written here.
    pub(super) fn take(&mut self, edit: &TextEdit) {
        let own = &self.content.text;
        let copied = self.taken.as_ref().is_some_and(|(_, text)| text == own)
            || self.pasted.as_ref().is_some_and(|p| &p.text == own);
        if edit.text.trim().is_empty() || !(copied || own.trim().is_empty()) {
            return;
        }
        self.pasted = None;
        self.taken = Some((doc_from_edit(edit), edit.text.clone()));
        self.content = TextEdit::new(edit.text.clone());
        self.content.set_caret(edit.text.len());
    }
}

impl SnippetUi {
    /// What is filled in moves to the workspace that takes over; what was sent did not go.
    pub(in crate::ui) fn take_drafts<'a>(&mut self, old: impl Iterator<Item = &'a mut SnippetUi>) {
        for w in old {
            let drafts = w.drafts.values_mut();
            for d in drafts.chain(w.aside.iter_mut().map(|(_, d)| d)) {
                (d.asked, d.sent) = (false, 0);
            }
            self.keep(w, &Sends::new());
        }
    }

    /// Takes over what is filled in in `old`, whose window closes. A send of it runs on.
    pub(in crate::ui) fn keep(&mut self, old: &mut SnippetUi, sends: &Sends) {
        for (key, draft) in old.drafts.drain().chain(old.aside.drain(..)) {
            self.add(key, draft, sends);
        }
    }

    /// Takes over `draft` of box `key`. One that is being sent keeps to itself: its text goes once
    /// it is posted.
    pub(super) fn add(&mut self, key: String, draft: Draft, sends: &Sends) {
        let on_screen = self.shows(&key);
        let sending = draft.sending(&key, sends);
        match self.drafts.entry(key) {
            Entry::Vacant(slot) => _ = slot.insert(draft),
            Entry::Occupied(own)
                if own.get().sending(own.key(), sends)
                    || sending && (on_screen || !own.get().is_blank()) =>
            {
                self.aside.push((own.key().clone(), draft));
            }
            Entry::Occupied(mut own) => own.get_mut().join(draft),
        }
    }

    /// The drafts kept aside that can be joined by now.
    pub(super) fn join_aside(&mut self, sends: &Sends) {
        for (key, draft) in std::mem::take(&mut self.aside) {
            self.add(key, draft, sends);
        }
    }

    /// What is filled in for box `key`, unless its dialog is open.
    pub(super) fn give(&mut self, key: &str) -> Vec<Draft> {
        let mut out: Vec<Draft> = (self.aside.extract_if(.., |(k, _)| k == key))
            .map(|(_, d)| d)
            .collect();
        if !self.shows(key) {
            out.extend(self.drafts.remove(key));
        }
        out
    }

    /// The draft of box `key` that send `from` was made of.
    pub(super) fn sent_as(&mut self, key: &str, from: u64) -> Option<&mut Draft> {
        let aside = self.aside.iter_mut().filter(|(k, _)| k == key);
        let mut all = self
            .drafts
            .get_mut(key)
            .into_iter()
            .chain(aside.map(|(_, d)| d));
        all.find(|d| from > 0 && d.sent == from)
    }

    /// Takes that draft out.
    pub(super) fn take_sent(&mut self, key: &str, from: u64) -> Option<Draft> {
        if self.drafts.get(key).is_some_and(|d| d.sent == from) {
            return self.drafts.remove(key);
        }
        let own = |(k, d): &(String, Draft)| k == key && d.sent == from;
        Some(self.aside.remove(self.aside.iter().position(own)?).1)
    }

    /// The dialog of box `key` is open.
    pub(super) fn shows(&self, key: &str) -> bool {
        self.open.as_ref().is_some_and(|o| o.key == key)
    }

    pub(in crate::ui) fn is_open(&self) -> bool {
        self.open.is_some()
    }

    pub(super) fn draft(&self) -> Option<(&str, &Draft)> {
        let key = &self.open.as_ref()?.key;
        Some((key, self.drafts.get(key)?))
    }

    pub(super) fn draft_mut(&mut self) -> Option<&mut Draft> {
        self.drafts.get_mut(&self.open.as_ref()?.key)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn draft(title: &str, text: &str) -> Draft {
        Draft {
            title: TextEdit::new(title),
            content: TextEdit::new(text),
            ..Draft::new()
        }
    }

    #[test]
    fn two_drafts_of_one_box_join_without_losing_a_word() {
        for (title, joined) in [("notes", "one\n\ntwo"), ("other", "one\n\nother\n\ntwo")] {
            let mut own = draft("notes", "one");
            own.join(draft(title, "two"));
            assert_eq!(own.title.text, "notes");
            assert_eq!(own.content.text, joined);
        }
    }

    #[test]
    fn a_draft_that_is_being_sent_is_joined_only_after_it_failed() {
        let sends = Sends::new();
        let mut ui = SnippetUi::default();
        ui.add("C1".into(), draft("", "mine"), &sends);
        let mut sent = draft("", "sent");
        (sent.asked, sent.sent) = (true, 7);
        ui.add("C1".into(), sent, &sends);
        assert_eq!(ui.drafts["C1"].content.text, "mine");
        ui.sent_as("C1", 7).expect("aside").asked = false;
        ui.join_aside(&sends);
        assert_eq!(ui.drafts["C1"].content.text, "mine\n\nsent");
    }
}
