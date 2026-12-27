//! Text typed in a form that Slack did not take: kept by form and target, the newest attempt
//! only, so that opening the form again starts from it. In memory only. It goes with a newer
//! attempt, with [`crate::Command::DropRefusedForm`] and on sign-out.

use crate::channels::PersonRow;
use crate::{ClearAfter, EmojiRef};
use std::collections::HashMap;
use std::sync::Arc;

/// A form and what it is about.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum FormKey {
    Status,
    /// A conversation's.
    Topic(String),
    Description(String),
    NewSection,
    /// A section's id.
    Section(String),
    /// "Add people" of a conversation.
    People(String),
    Keywords,
}

/// What the form held.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FormText {
    Status {
        text: String,
        emoji: Option<EmojiRef>,
        clear: ClearAfter,
        /// How a chosen end reads.
        end_label: String,
        pause: bool,
    },
    /// A topic, a description or the keywords.
    Text(String),
    Section {
        name: String,
        emoji: String,
    },
    People(Vec<PersonRow>),
}

#[derive(Default)]
pub(crate) struct RefusedForms {
    kept: Arc<HashMap<FormKey, FormText>>,
    /// The newest attempt of each form: an earlier one's refusal is out of date.
    sent: HashMap<FormKey, u64>,
    next: u64,
}

impl RefusedForms {
    /// The form's text is on its way: what was kept of it goes. Returns the attempt's id.
    pub fn sending(&mut self, key: &FormKey) -> u64 {
        self.next += 1;
        self.sent.insert(key.clone(), self.next);
        self.drop_kept(key);
        self.next
    }

    /// Attempt `id` was not taken.
    pub fn refused(&mut self, key: &FormKey, id: u64, text: FormText) {
        if self.sent.get(key) == Some(&id) {
            Arc::make_mut(&mut self.kept).insert(key.clone(), text);
        }
    }

    pub fn drop_kept(&mut self, key: &FormKey) {
        if self.kept.contains_key(key) {
            Arc::make_mut(&mut self.kept).remove(key);
        }
    }

    /// Forgets everything, attempts on their way too.
    pub fn clear(&mut self) {
        self.sent.clear();
        self.kept = Default::default();
    }

    pub fn list(&self) -> Arc<HashMap<FormKey, FormText>> {
        self.kept.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_newest_attempt_is_kept() {
        let mut forms = RefusedForms::default();
        let key = FormKey::Keywords;
        let first = forms.sending(&key);
        let second = forms.sending(&key);
        forms.refused(&key, first, FormText::Text("one".into()));
        assert!(forms.list().is_empty());
        forms.refused(&key, second, FormText::Text("two".into()));
        assert_eq!(forms.list()[&key], FormText::Text("two".into()));
        forms.sending(&key);
        assert!(forms.list().is_empty());
        let third = forms.sending(&key);
        forms.clear();
        forms.refused(&key, third, FormText::Text("late".into()));
        assert!(forms.list().is_empty());
    }
}
