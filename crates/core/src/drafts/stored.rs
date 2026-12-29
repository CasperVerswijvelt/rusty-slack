//! What this run knows of each draft in the cache file.

use super::{Edit, Unsaved, put};
use crate::kept_edits;
use slack_store::Store;

/// The draft of a key in the cache file, as far as this run knows.
#[derive(Default, PartialEq)]
pub(super) enum Stored {
    /// This run neither wrote nor read it: the row says it ([`Unsaved::read_stored`]).
    #[default]
    Unread,
    Is(String),
    /// A write failed, or the file is damaged or was rebuilt. Only a write ends it.
    InDoubt,
}

impl Unsaved {
    /// The draft of `key` in the cache file is `text`; `None` when that is in doubt.
    pub(super) fn stored(&self, key: &str, text: Option<&str>) {
        // The row of a message edit also goes with its message.
        if kept_edits::message_of(key).is_none()
            && let Some(e) = self.edits.lock().unwrap().get_mut(key)
        {
            e.stored = text.map_or(Stored::InDoubt, |t| Stored::Is(t.to_string()));
        }
    }

    /// Reads the drafts an earlier run left for the keys of this one; the caller holds
    /// [`Unsaved::lock_disk`]. One with no row, or that cannot be read, stays unread.
    pub(super) fn read_stored(&self, store: &Store) {
        let mut edits = self.edits.lock().unwrap();
        let unread = |(key, e): &(&String, &mut Edit)| {
            e.stored == Stored::Unread && kept_edits::message_of(key).is_none()
        };
        let mut unread: Vec<_> = edits.iter_mut().filter(unread).collect();
        // A cache in memory is not on disk.
        if unread.is_empty() || store.path().is_none() {
            return;
        }
        let rows = store.drafts_timed().unwrap_or_default();
        for (key, e) in &mut unread {
            if let Some((_, text, _)) = rows.iter().find(|row| row.0 == **key) {
                e.stored = Stored::Is(text.clone());
            }
        }
    }

    /// No draft is known to be on disk: the cache file is damaged or was rebuilt.
    pub fn doubt_stored(&self) {
        for e in self.edits.lock().unwrap().values_mut() {
            e.stored = Stored::InDoubt;
        }
    }

    /// [`put`], and remembers what is on disk; the caller holds [`Unsaved::lock_disk`].
    pub(super) fn put(&self, store: &Store, key: &str, text: &str) -> slack_store::Result<()> {
        let done = put(store, key, text);
        // A cache in memory is not on disk.
        let known = done.is_ok() && store.path().is_some();
        self.stored(key, known.then_some(text));
        done
    }
}
