//! Read state the user sets: mark unread (D12) and mark all read (D11), in the model.
//!
//! Slack's read position is the only truth: every server value shows as it is, except for a
//! conversation with a wish still to send ([`Model::wished`]). A local mark shows at once and
//! leaves its cursor as the conversation's wish; one drain sends each wish as it is at send
//! time, so Slack ends at the user's last action.

use crate::model::{Model, ReadState};
use crate::view::ts_num;
use std::collections::{HashMap, HashSet, VecDeque};
use tokio::time::Instant;

/// The Slack ts one microsecond before `ts`: the cursor that leaves the message at `ts`
/// unread (D12).
pub fn ts_before(ts: &str) -> String {
    let (secs, micros) = ts_num(ts);
    match micros.checked_sub(1) {
        Some(m) => format!("{secs}.{m:06}"),
        None => format!("{}.999999", secs - 1),
    }
}

#[derive(Default)]
pub(crate) struct ReadMarks {
    /// Conversations marked unread: seeing their newest message does not mark them read until
    /// they are opened again (or Esc).
    pub held: HashSet<String>,
    /// The cursor the user last asked for, by conversation, until Slack took it.
    pub wishes: HashMap<String, String>,
    /// Conversations with a wish, in the order to send them.
    pub queue: VecDeque<String>,
    /// The drain of the queue runs.
    pub draining: bool,
    /// The last mark all read, while its undo is offered.
    pub all: Option<MarkAll>,
}

pub(crate) struct MarkAll {
    /// (conversation, read state before, cursor it set).
    pub entries: Vec<(String, ReadState, Option<String>)>,
    pub since: Instant,
}

impl Model {
    /// Moves the read cursor of `channel` (and the open divider) to just before message `ts`,
    /// so it and all after it are unread, and holds off the auto read (D12). Returns whether
    /// the drain must start.
    pub fn mark_unread(&mut self, channel: &str, ts: &str) -> bool {
        let cursor = ts_before(ts);
        let latest = self.latest(channel);
        let Some(c) = self.convs.iter_mut().find(|c| c.id == channel) else {
            return false;
        };
        c.last_read = Some(cursor.clone());
        c.unread = latest
            .or_else(|| c.latest_ts.clone())
            .is_some_and(|l| ts_num(&l) > ts_num(&cursor));
        if self.selected.as_deref() == Some(channel) {
            self.divider_cursor = Some(cursor);
        }
        self.reads.held.insert(channel.to_string());
        if self.pending_mark.as_ref().is_some_and(|p| p.0 == channel) {
            self.pending_mark = None;
        }
        self.wish(channel)
    }

    /// `channel` was marked unread and not opened again since: no auto read.
    pub fn auto_read_held(&self, channel: &str) -> bool {
        self.reads.held.contains(channel)
    }

    /// `channel` has a local mark Slack has not taken yet: server values leave its read state
    /// alone, so they never fight the user's last action.
    pub fn wished(&self, channel: &str) -> bool {
        self.reads.wishes.contains_key(channel)
    }

    /// Makes the local cursor of `channel` its wish and queues it. Returns whether the drain
    /// must start.
    pub(crate) fn wish(&mut self, channel: &str) -> bool {
        let Some(ts) = self
            .convs
            .iter()
            .find(|c| c.id == channel)
            .and_then(|c| c.last_read.clone())
        else {
            return false;
        };
        self.reads.wishes.insert(channel.to_string(), ts);
        if !self.reads.queue.iter().any(|q| q == channel) {
            self.reads.queue.push_back(channel.to_string());
        }
        !std::mem::replace(&mut self.reads.draining, true)
    }

    /// The next conversation with a wish to send; `None` ends the drain.
    pub(crate) fn next_wish(&mut self) -> Option<String> {
        while let Some(channel) = self.reads.queue.pop_front() {
            if self.wished(&channel) {
                return Some(channel);
            }
        }
        self.reads.draining = false;
        None
    }

    /// Marks every unread conversation read at once (D11), replacing the last batch. Returns
    /// how many it marked and whether the drain must start.
    pub fn mark_all(&mut self) -> (usize, bool) {
        let ids: Vec<(String, String)> = self
            .convs
            .iter()
            .filter(|c| c.unread || c.mentions > 0)
            .filter_map(|c| Some((c.id.clone(), self.latest(&c.id)?)))
            .collect();
        let mut entries = Vec::new();
        let mut start = false;
        for (channel, ts) in ids {
            let Some(before) = self.mark(&channel, &ts) else {
                continue;
            };
            self.reads.held.remove(&channel);
            if self.pending_mark.as_ref().is_some_and(|p| p.0 == channel) {
                self.pending_mark = None;
            }
            start |= self.wish(&channel);
            let after = self.reads.wishes.get(&channel).cloned();
            entries.push((channel, before, after));
        }
        let n = entries.len();
        if n > 0 {
            self.reads.all = Some(MarkAll {
                entries,
                since: Instant::now(),
            });
        }
        (n, start)
    }

    /// Ends the last mark all read within `window`: each conversation whose cursor is still
    /// the one it set goes back, and its old cursor becomes the wish (none: no wish). `None`
    /// when there is nothing to undo; else the conversations put back and whether the drain
    /// must start.
    pub fn undo_mark_all(&mut self, window: std::time::Duration) -> Option<(Vec<String>, bool)> {
        let all = self.reads.all.take()?;
        if all.since.elapsed() > window {
            return None;
        }
        let mut restored = Vec::new();
        let mut start = false;
        for (channel, before, after) in all.entries {
            let Some(c) = self
                .convs
                .iter_mut()
                .find(|c| c.id == channel && c.last_read == after)
            else {
                continue;
            };
            (c.unread, c.mentions, c.last_read) = before;
            if c.last_read.is_some() {
                start |= self.wish(&channel);
            } else {
                self.reads.wishes.remove(&channel);
            }
            restored.push(channel);
        }
        Some((restored, start))
    }
}
