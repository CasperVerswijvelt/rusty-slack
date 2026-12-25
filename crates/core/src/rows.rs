//! Loaded messages with their rows kept between publishes: a publish builds only the rows
//! whose message, previous message (grouping, day separator) or "New" divider changed.

pub(crate) mod content;

use crate::mrkdwn::NameLookup;
use crate::view::{MessageRow, RowContext, SendState, build_row, divider_index, ts_num};
use slack_store::MessageRecord;
use std::collections::HashMap;
use std::hash::Hash;
use std::ops::{Deref, Range};
use std::sync::Arc;

/// Messages oldest first, each with its row once built. Every change goes through these
/// methods, which drop the rows it affects.
#[derive(Default)]
pub(crate) struct Messages {
    recs: Vec<MessageRecord>,
    /// The built row of each message; `None` is built at the next publish.
    rows: Vec<Option<Arc<MessageRow>>>,
    /// What the rows were built with; another key builds them all again.
    built_for: Option<RowKey>,
    /// The ts of the message whose row carries the "New" divider.
    divider: Option<String>,
}

/// Everything a row depends on besides its message and the previous one.
#[derive(Clone, PartialEq)]
pub(crate) struct RowKey {
    /// Changes whenever a user or channel name may have.
    pub names: (u64, u64),
    /// Changes whenever the custom emoji list does.
    pub emoji: u64,
    /// Changes whenever the user groups do.
    pub groups: u64,
    pub self_id: Option<String>,
    pub tz: chrono_tz::Tz,
    /// Changes whenever the saved set does (D7).
    pub saved: u64,
    /// Changes whenever a status ends (D10), or the day its end is worded from; a changed status
    /// is a user change.
    pub status: (u64, i64),
    /// Changes whenever a pin does ("Pinned by").
    pub pins: u64,
    /// Your keywords, highlighted in rows.
    pub keywords: Vec<String>,
    /// Changes whenever the way times are written does.
    pub display: u64,
}

impl Deref for Messages {
    type Target = [MessageRecord];
    fn deref(&self) -> &[MessageRecord] {
        &self.recs
    }
}

impl From<Vec<MessageRecord>> for Messages {
    fn from(recs: Vec<MessageRecord>) -> Self {
        let mut m = Messages::default();
        m.set(recs);
        m
    }
}

impl Messages {
    /// Replaces `range` with `new`; the message after them gets a new previous one.
    pub fn splice(&mut self, range: Range<usize>, new: Vec<MessageRecord>) -> Vec<MessageRecord> {
        let added = new.len();
        let at = range.start + added;
        let removed = self.recs.splice(range.clone(), new).collect::<Vec<_>>();
        self.rows.splice(range, std::iter::repeat_n(None, added));
        if let Some(r) = self.rows.get_mut(at) {
            *r = None;
        }
        removed
    }

    pub fn set(&mut self, recs: Vec<MessageRecord>) {
        self.splice(0..self.recs.len(), recs);
        // A long list's room is not kept for the next one.
        self.recs.shrink_to(1000);
    }

    pub fn clear(&mut self) {
        self.set(Vec::new());
    }

    pub fn insert(&mut self, at: usize, rec: MessageRecord) {
        self.splice(at..at, vec![rec]);
    }

    pub fn remove(&mut self, at: usize) -> MessageRecord {
        self.splice(at..at + 1, Vec::new()).remove(0)
    }

    /// Runs `f` on message `ts`. Returns whether it is there.
    pub fn update(&mut self, ts: &str, mut f: impl FnMut(&mut MessageRecord)) -> bool {
        let mut found = false;
        for i in 0..self.recs.len() {
            if self.recs[i].ts == ts {
                f(&mut self.recs[i]);
                self.rows[i] = None;
                if let Some(r) = self.rows.get_mut(i + 1) {
                    *r = None;
                }
                found = true;
            }
        }
        found
    }

    /// Builds the row of message `ts` again: something it shows besides its message changed.
    pub fn redraw(&mut self, ts: &str) {
        for (m, row) in self.recs.iter().zip(&mut self.rows) {
            if m.ts == ts {
                *row = None;
            }
        }
    }

    /// The rows of the messages, then of `local` (messages not sent yet), equal to
    /// [`crate::view_rows::rows_with_local`] over the same input. Builds only what changed.
    pub fn rows(
        &mut self,
        local: &[(&MessageRecord, u64, SendState)],
        names: &impl NameLookup,
        key: RowKey,
        ctx: RowContext,
    ) -> Vec<Arc<MessageRow>> {
        let tz = key.tz;
        let keywords = key.keywords.clone();
        let keywords = &keywords[..];
        if self.built_for.as_ref() != Some(&key) {
            self.rows.iter_mut().for_each(|r| *r = None);
            self.built_for = Some(key);
        }
        let divider = divider_index(&self.recs, ctx);
        let divider_ts = divider.map(|i| self.recs[i].ts.as_str());
        if self.divider.as_deref() != divider_ts {
            // The row that carried it, found in ts order.
            if let Some(old) = self.divider.take() {
                let key = ts_num(&old);
                let at = self.recs.partition_point(|m| ts_num(&m.ts) < key);
                if self.recs.get(at).is_some_and(|m| m.ts == old) {
                    self.rows[at] = None;
                }
            }
            if let Some(i) = divider {
                self.rows[i] = None;
            }
            self.divider = divider_ts.map(str::to_string);
        }
        let mut out = Vec::with_capacity(self.recs.len() + local.len());
        for i in 0..self.recs.len() {
            let row = match &self.rows[i] {
                Some(r) => r.clone(),
                None => {
                    let prev = i.checked_sub(1).map(|p| &self.recs[p]);
                    let new_divider = divider == Some(i);
                    let r = Arc::new(marked(
                        build_row(&self.recs[i], prev, names, tz, ctx, new_divider, None),
                        keywords,
                    ));
                    self.rows[i] = Some(r.clone());
                    r
                }
            };
            out.push(row);
        }
        // Few, and they follow the newest message: built every time.
        let mut prev = self.recs.last();
        for &(m, id, state) in local {
            out.push(Arc::new(marked(
                build_row(m, prev, names, tz, ctx, false, Some((id, state))),
                keywords,
            )));
            prev = Some(m);
        }
        out
    }
}

/// `row` with its keyword matches.
fn marked(mut row: MessageRow, keywords: &[String]) -> MessageRow {
    row.keyword_hits = crate::notify_prefs::span_hits(&row.spans, keywords);
    row
}

/// Rows of single messages shown out of context (Later, Activity), kept between publishes.
/// An entry is reused while its message equals the one it was built from and the [`RowKey`] is
/// the same; entries not asked for in a publish are dropped. `K` names an entry: (channel, ts)
/// for Later, the item key for Activity (two items can show one message).
pub(crate) struct EntryRows<K = (String, String)> {
    built_for: Option<RowKey>,
    /// Built at the previous publish.
    old: HashMap<K, (MessageRecord, Arc<MessageRow>)>,
    /// Built or kept at this publish; replaces `old` at [`EntryRows::finish`].
    next: HashMap<K, (MessageRecord, Arc<MessageRow>)>,
}

impl<K> Default for EntryRows<K> {
    fn default() -> Self {
        EntryRows {
            built_for: None,
            old: HashMap::new(),
            next: HashMap::new(),
        }
    }
}

impl<K: Hash + Eq> EntryRows<K> {
    /// Starts a publish; another key forgets every row.
    pub fn start(&mut self, key: &RowKey) {
        if self.built_for.as_ref() != Some(key) {
            self.old.clear();
            self.built_for = Some(key.clone());
        }
        self.next.clear();
    }

    /// The row of entry `id` showing `m`, built only when `m` changed since the last publish.
    pub fn row(
        &mut self,
        id: K,
        m: &MessageRecord,
        names: &impl NameLookup,
        tz: chrono_tz::Tz,
        ctx: RowContext,
    ) -> Arc<MessageRow> {
        let kept = match self.old.remove(&id) {
            Some(hit) => Some(hit),
            None => self.next.remove(&id),
        };
        let (rec, row) = match kept {
            Some((rec, row)) if rec == *m => (rec, row),
            _ => {
                let keywords = self.built_for.as_ref().map_or(&[][..], |k| &k.keywords);
                let row = build_row(m, None, names, tz, ctx, false, None);
                (m.clone(), Arc::new(marked(row, keywords)))
            }
        };
        self.next.insert(id, (rec, row.clone()));
        row
    }

    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.old.len()
    }

    /// Ends the publish: only the rows it used stay.
    pub fn finish(&mut self) {
        std::mem::swap(&mut self.old, &mut self.next);
    }
}

#[cfg(test)]
mod tests;
