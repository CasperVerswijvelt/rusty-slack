//! Read state the user sets: mark unread (D12) and mark all read (D11), in the model.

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

/// Unechoed sent cursors kept per conversation.
const SENT_KEEP: usize = 8;

/// Read marks the user made that the model must remember. A conversation's read cursor is
/// what the user wants Slack to hold: every mark sends it as it is at send time.
#[derive(Default)]
pub(crate) struct ReadMarks {
    /// Conversations marked unread: seeing their newest message does not mark them read until
    /// they are opened again (or Esc).
    pub held: HashSet<String>,
    /// Cursors sent and not echoed yet, by conversation, the last [`SENT_KEEP`]: their echoes
    /// are our own.
    pub sent: HashMap<String, VecDeque<String>>,
    /// The cursor Slack holds as far as we know (our send it took, an echo from another
    /// device, counts), by conversation.
    pub acked: HashMap<String, String>,
    /// The marks of mark all read still to send, and the last batch while it can be undone.
    pub all: Option<MarkAll>,
    /// A drain of the queued marks runs.
    pub draining: bool,
}

pub(crate) struct MarkAll {
    pub entries: Vec<MarkAllEntry>,
    /// When it was last asked for: the undo is offered for the toast's time.
    pub since: Instant,
}

#[derive(Clone)]
pub(crate) struct MarkAllEntry {
    pub channel: String,
    /// Before the mark, to put back.
    pub before: ReadState,
    /// The cursor after the local mark: put back only while it is still there.
    pub after: Option<String>,
    pub state: MarkState,
    /// In the last batch, within its undo window.
    pub undoable: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MarkState {
    Queued,
    InFlight,
    Sent,
    Failed,
}

/// What [`Model::undo_mark_all`] put back.
pub(crate) struct MarkAllUndo {
    /// Sent conversations that had a cursor: Slack marks them back.
    pub remark: Vec<String>,
    /// Every conversation put back, for the cache.
    pub restored: Vec<String>,
}

/// What [`Model::mark_unread`] changed, to put back.
pub(crate) struct UnreadUndo {
    pub cursor: String,
    pub before: ReadState,
    /// The divider before, when the conversation is open.
    pub divider: Option<Option<String>>,
}

impl Model {
    /// Moves the read cursor of `channel` (and the open divider) to just before message `ts`,
    /// so it and all after it are unread, and holds off the auto read (D12).
    pub fn mark_unread(&mut self, channel: &str, ts: &str) -> Option<UnreadUndo> {
        let cursor = ts_before(ts);
        let latest = self.latest(channel);
        let c = self.convs.iter_mut().find(|c| c.id == channel)?;
        let before = (c.unread, c.mentions, c.last_read.clone());
        c.last_read = Some(cursor.clone());
        c.unread = latest
            .or_else(|| c.latest_ts.clone())
            .is_some_and(|l| ts_num(&l) > ts_num(&cursor));
        let divider = (self.selected.as_deref() == Some(channel))
            .then(|| self.divider_cursor.replace(cursor.clone()));
        self.reads.held.insert(channel.to_string());
        if self.pending_mark.as_ref().is_some_and(|p| p.0 == channel) {
            self.pending_mark = None;
        }
        // A queued mark all read would mark it read again.
        if let Some(all) = &mut self.reads.all {
            all.entries
                .retain(|e| e.channel != channel || e.state != MarkState::Queued);
        }
        Some(UnreadUndo {
            cursor,
            before,
            divider,
        })
    }

    /// Undoes [`Model::mark_unread`] where nothing moved the cursor since; `false` when
    /// something did.
    pub fn restore_unread(&mut self, channel: &str, undo: UnreadUndo) -> bool {
        if let Some(c) = self
            .convs
            .iter_mut()
            .find(|c| c.id == channel && c.last_read.as_ref() == Some(&undo.cursor))
        {
            (c.unread, c.mentions, c.last_read) = undo.before;
            self.reads.held.remove(channel);
        } else {
            return false;
        }
        if let Some(divider) = undo.divider
            && self.selected.as_deref() == Some(channel)
            && self.divider_cursor.as_ref() == Some(&undo.cursor)
        {
            self.divider_cursor = divider;
        }
        true
    }

    /// `channel` was marked unread and not opened again since: no auto read.
    pub fn auto_read_held(&self, channel: &str) -> bool {
        self.reads.held.contains(channel)
    }

    /// Our own echo of a mark at `ts`, matched to its send once: the model already shows the
    /// cursor wanted now.
    pub fn own_echo(&mut self, channel: &str, ts: &str) -> bool {
        self.forget_sent(channel, ts)
    }

    /// Drops one sent `ts` of `channel` (echoed, or Slack refused it); whether it was there.
    pub(crate) fn forget_sent(&mut self, channel: &str, ts: &str) -> bool {
        let Some(sent) = self.reads.sent.get_mut(channel) else {
            return false;
        };
        let Some(i) = sent.iter().position(|s| s == ts) else {
            return false;
        };
        sent.remove(i);
        true
    }

    /// The cursor to send for `channel` now, noted as sent; `None` when there is none or
    /// Slack already holds it.
    pub fn next_mark(&mut self, channel: &str) -> Option<String> {
        let ts = self
            .convs
            .iter()
            .find(|c| c.id == channel)?
            .last_read
            .clone()?;
        if self.reads.acked.get(channel) == Some(&ts) {
            return None;
        }
        let sent = self.reads.sent.entry(channel.to_string()).or_default();
        if sent.len() == SENT_KEEP {
            sent.pop_front();
        }
        sent.push_back(ts.clone());
        Some(ts)
    }

    /// Marks every unread conversation read at once (D11) and queues their marks. A batch
    /// older than `window` can no longer be undone. Returns how many it marked.
    pub fn mark_all(&mut self, window: std::time::Duration) -> usize {
        let ids: Vec<(String, String)> = self
            .convs
            .iter()
            .filter(|c| c.unread || c.mentions > 0)
            .filter_map(|c| Some((c.id.clone(), self.latest(&c.id)?)))
            .collect();
        let mut entries = Vec::new();
        for (channel, ts) in ids {
            let Some(before) = self.mark(&channel, &ts) else {
                continue;
            };
            self.reads.held.remove(&channel);
            if self.pending_mark.as_ref().is_some_and(|p| p.0 == channel) {
                self.pending_mark = None;
            }
            let after = self
                .convs
                .iter()
                .find(|c| c.id == channel)
                .and_then(|c| c.last_read.clone());
            entries.push(MarkAllEntry {
                channel,
                before,
                after,
                state: MarkState::Queued,
                undoable: true,
            });
        }
        let n = entries.len();
        if n == 0 {
            return 0;
        }
        let all = self.reads.all.get_or_insert_with(|| MarkAll {
            entries: Vec::new(),
            since: Instant::now(),
        });
        if all.since.elapsed() > window {
            // The old batch: only its marks still to send stay, and no undo covers them.
            all.entries
                .retain(|e| matches!(e.state, MarkState::Queued | MarkState::InFlight));
            for e in &mut all.entries {
                e.undoable = false;
            }
        }
        all.entries.extend(entries);
        all.since = Instant::now();
        n
    }

    /// Puts back the read state of a mark-all entry, where nothing moved its cursor since.
    pub fn restore_entry(&mut self, e: &MarkAllEntry) -> bool {
        let Some(c) = self
            .convs
            .iter_mut()
            .find(|c| c.id == e.channel && c.last_read == e.after)
        else {
            return false;
        };
        (c.unread, c.mentions, c.last_read) = e.before.clone();
        true
    }

    /// Ends the last mark all read within `window`: every entry of its batch not failed goes
    /// back to its old state and leaves the queue. `None` when there is nothing to undo.
    pub fn undo_mark_all(&mut self, window: std::time::Duration) -> Option<MarkAllUndo> {
        let all = self.reads.all.as_mut()?;
        if all.since.elapsed() > window || !all.entries.iter().any(|e| e.undoable) {
            return None;
        }
        let (undone, left): (Vec<_>, _) = std::mem::take(&mut all.entries)
            .into_iter()
            .partition(|e| e.undoable);
        all.entries = left;
        let mut remark = Vec::new();
        let mut restored = Vec::new();
        for e in &undone {
            if e.state == MarkState::Failed || !self.restore_entry(e) {
                continue;
            }
            restored.push(e.channel.clone());
            // An entry in flight is marked back by its drain, which sends the cursor now.
            if e.state == MarkState::Sent && e.before.2.is_some() {
                remark.push(e.channel.clone());
            }
        }
        Some(MarkAllUndo { remark, restored })
    }
}
