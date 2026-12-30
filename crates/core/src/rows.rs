//! Loaded messages with their rows kept between publishes: a publish builds only the rows
//! whose message, previous message (grouping, day separator) or "New" divider changed.

mod attached;
pub(crate) mod card_pictures;
pub(crate) mod content;
pub(crate) mod notes;
pub(crate) mod runs;
pub(crate) mod table;

use crate::mrkdwn::{NameLookup, UserMark};
use crate::view::{MessageRow, RowContext, SendState, build_row, divider_index, ts_num};
use crate::view_rows::{local_time, settle_local};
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
    rows: Vec<Option<Built>>,
    /// What the rows were built with; with another key, those it changes are built again.
    built_for: Option<RowKey>,
    /// The ts of the message whose row carries the "New" divider.
    divider: Option<String>,
    /// The rows of runs of join and leave lines.
    runs: runs::Runs,
}

/// A row and the users it shows, as [`NameLookup::noting`] gives them.
struct Built {
    row: Arc<MessageRow>,
    users: Option<Box<[UserMark]>>,
}

impl Built {
    fn new(names: &impl NameLookup, build: impl FnOnce() -> MessageRow) -> Self {
        let (row, users) = names.noting(build);
        Built {
            row: Arc::new(row),
            users,
        }
    }

    /// Shows none of the `changed` users (`None`: anything may have changed).
    fn stays(&self, changed: Option<&[UserMark]>) -> bool {
        match (changed, &self.users) {
            (Some(changed), Some(users)) => !users.iter().any(|u| changed.contains(u)),
            _ => false,
        }
    }
}

/// Everything a row depends on besides its message and the previous one.
#[derive(Clone, PartialEq)]
pub(crate) struct RowKey {
    /// The generations of the users and of the channel names.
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
    /// [`crate::hidden_files::HiddenFiles::generation`].
    pub hidden_files: u64,
}

impl RowKey {
    /// The users changed from this key to `now`; `None` when more than users changed.
    fn changed_users(&self, now: &RowKey, names: &impl NameLookup) -> Option<Vec<UserMark>> {
        let users_now = RowKey {
            names: (now.names.0, self.names.1),
            ..self.clone()
        };
        let only_users = users_now == *now;
        only_users.then(|| names.changed_since(self.names.0))?
    }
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
        self.rows
            .splice(range, std::iter::repeat_with(|| None).take(added));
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

    /// The ts of every message with file `id`.
    pub fn with_file(&self, id: &str) -> Vec<String> {
        let has = |m: &&MessageRecord| m.files.iter().any(|f| f.id == id);
        self.recs.iter().filter(has).map(|m| m.ts.clone()).collect()
    }

    /// Whether the row of the message at `at` is still to be built.
    pub fn unbuilt(&self, at: usize) -> bool {
        self.rows.get(at).is_some_and(|r| r.is_none())
    }

    /// Builds the row of message `ts` again: something it shows besides its message changed.
    pub fn redraw(&mut self, ts: &str) {
        for (m, row) in self.recs.iter().zip(&mut self.rows) {
            if m.ts == ts {
                *row = None;
            }
        }
    }

    /// [`Messages::rows`] as the conversation `channel` ("#general") lists them: runs of join
    /// and leave lines are one row each.
    pub fn channel_rows(
        &mut self,
        local: &[(&MessageRecord, u64, SendState)],
        names: &impl NameLookup,
        key: RowKey,
        ctx: RowContext,
        channel: &str,
    ) -> Vec<Arc<MessageRow>> {
        let rows = self.rows(local, names, key, ctx);
        self.runs.collapse(rows, channel)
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
            let old = self.built_for.as_ref();
            let changed = old.and_then(|old| old.changed_users(&key, names));
            for row in &mut self.rows {
                row.take_if(|r| !r.stays(changed.as_deref()));
            }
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
                Some(r) => r.row.clone(),
                None => {
                    let prev = i.checked_sub(1).map(|p| &self.recs[p]);
                    let new_divider = divider == Some(i);
                    let build =
                        || build_row(&self.recs[i], prev, names, tz, ctx, new_divider, None);
                    let built = Built::new(names, || marked(build(), keywords));
                    let row = built.row.clone();
                    self.rows[i] = Some(built);
                    row
                }
            };
            out.push(row);
        }
        // Few, and they follow the newest message: built every time.
        let mut prev = self.recs.last();
        let mut newest = prev.map(|m| local_time(&m.ts, tz).date_naive());
        for &(m, id, state) in local {
            let mut row = build_row(m, prev, names, tz, ctx, false, Some((id, state)));
            settle_local(&mut row, &m.ts, &mut newest, tz);
            out.push(Arc::new(marked(row, keywords)));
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
/// the same but for users it does not show; entries not asked for in a publish are dropped. `K`
/// names an entry: (channel, ts) for Later, the item key for Activity (two items can show one
/// message).
pub(crate) struct EntryRows<K = (String, String)> {
    built_for: Option<RowKey>,
    /// Built at the previous publish.
    old: HashMap<K, (MessageRecord, Built)>,
    /// Built or kept at this publish; replaces `old` at [`EntryRows::finish`].
    next: HashMap<K, (MessageRecord, Built)>,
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
    /// Starts a publish; another key forgets the rows it may change.
    pub fn start(&mut self, key: &RowKey, names: &impl NameLookup) {
        if self.built_for.as_ref() != Some(key) {
            let old = self.built_for.as_ref();
            let changed = old.and_then(|old| old.changed_users(key, names));
            self.old.retain(|_, (_, r)| r.stays(changed.as_deref()));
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
        let (rec, built) = match kept {
            Some((rec, built)) if rec == *m => (rec, built),
            _ => {
                let keywords = self.built_for.as_ref().map_or(&[][..], |k| &k.keywords);
                let build = || build_row(m, None, names, tz, ctx, false, None);
                let built = Built::new(names, || marked(build(), keywords));
                (m.clone(), built)
            }
        };
        let row = built.row.clone();
        self.next.insert(id, (rec, built));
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
