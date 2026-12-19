//! Read state the user sets: mark unread (D12) and mark all read (D11), in the model.
//!
//! Slack's read position is the only truth: every server value shows as it is, except for a
//! conversation with a wish still to send ([`Model::wished`]). A local mark shows at once and
//! leaves its cursor as the conversation's wish; one drain sends each wish as it is at send
//! time, so Slack ends at the user's last action. A mark all read wish keeps the position of
//! its press, so later messages stay unread; a newer cursor from Slack raises it (another
//! device read further), nothing lowers it. Server values never cancel a wish. A single mark
//! goes first; the marks of a batch (mark all read, its undo) go `MARK_ALL_SPACING` apart.

use crate::model::{Model, ReadState};
use crate::view::ts_num;
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Arc;
use tokio::sync::Notify;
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
    /// Where each wish came from (a batch's wishes are spaced), and whether it left the
    /// conversation unread.
    pub kinds: HashMap<String, (Wish, bool)>,
    /// Wakes the drain from its spacing when a single mark comes.
    pub wake: Arc<Notify>,
    /// The drain of the queue runs.
    pub draining: bool,
    /// The last mark all read, while its undo is offered.
    pub all: Option<MarkAll>,
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Wish {
    Single,
    /// From mark all read: the position at the press, raised by newer server cursors.
    MarkAll,
    Undo,
}

/// What the drain does next.
pub(crate) enum Next {
    /// Send the wish of this conversation; `true` for a batch wish.
    Send(String, bool),
    /// Only batch wishes are left and the spacing is not over.
    Wait,
    Done,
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
        self.wish(channel, Wish::Single)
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

    /// The wish of `channel` as it goes out now: its cursor, kind and whether it marks unread.
    pub(crate) fn send_wish(&self, channel: &str) -> Option<(String, Wish, bool)> {
        let ts = self.reads.wishes.get(channel)?.clone();
        let (kind, unread) = *self.reads.kinds.get(channel)?;
        Some((ts, kind, unread))
    }

    /// Slack reports cursor `ts` for `channel`: a mark all read wish older than it moves up to
    /// it and stays queued, so a read on another device is not undone. Returns whether it
    /// moved; then the server value shows.
    pub(crate) fn raise_mark_all(&mut self, channel: &str, ts: &str) -> bool {
        let raise = self.would_raise(channel, ts);
        if raise {
            self.reads
                .wishes
                .insert(channel.to_string(), ts.to_string());
        }
        raise
    }

    /// Whether Slack's cursor `ts` for `channel` would raise its mark all read wish
    /// ([`Model::raise_mark_all`]), without changing it.
    pub(crate) fn would_raise(&self, channel: &str, ts: &str) -> bool {
        let r = &self.reads;
        r.kinds.get(channel).is_some_and(|k| k.0 == Wish::MarkAll)
            && r.wishes
                .get(channel)
                .is_some_and(|w| ts_num(ts) > ts_num(w))
    }

    /// Applies the raises a full sync found ([`Model::would_raise`]), once its write is done.
    pub(crate) fn apply_raises(&mut self, raises: &[(String, String)]) {
        for (channel, ts) in raises {
            self.raise_mark_all(channel, ts);
        }
    }

    /// Makes the local cursor of `channel` its wish and queues it. Returns whether the drain
    /// must start.
    pub(crate) fn wish(&mut self, channel: &str, kind: Wish) -> bool {
        let Some((ts, unread)) = self
            .convs
            .iter()
            .find(|c| c.id == channel)
            .and_then(|c| Some((c.last_read.clone()?, c.unread)))
        else {
            return false;
        };
        self.reads.wishes.insert(channel.to_string(), ts);
        self.reads.kinds.insert(channel.to_string(), (kind, unread));
        if !self.reads.queue.iter().any(|q| q == channel) {
            self.reads.queue.push_back(channel.to_string());
        }
        if kind == Wish::Single {
            self.reads.wake.notify_one();
        }
        !std::mem::replace(&mut self.reads.draining, true)
    }

    /// What the drain sends next: a single wish first, a batch one only when `spaced` (its
    /// spacing is over).
    pub(crate) fn next_wish(&mut self, spaced: bool) -> Next {
        let r = &mut self.reads;
        r.queue.retain(|c| r.wishes.contains_key(c));
        let single = r
            .queue
            .iter()
            .position(|c| r.kinds.get(c).is_some_and(|k| k.0 == Wish::Single));
        let at = match single {
            Some(i) => i,
            None if r.queue.is_empty() => {
                r.draining = false;
                return Next::Done;
            }
            None if spaced => 0,
            None => return Next::Wait,
        };
        Next::Send(r.queue.remove(at).unwrap_or_default(), single.is_none())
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
            start |= self.wish(&channel, Wish::MarkAll);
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
                start |= self.wish(&channel, Wish::Undo);
            } else {
                self.reads.wishes.remove(&channel);
            }
            restored.push(channel);
        }
        Some((restored, start))
    }
}
