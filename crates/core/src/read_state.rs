//! Read state the user sets: mark unread (D12) and mark all read (D11), in the model.
//!
//! Slack's read position is the only truth: every server value shows as it is, except for a
//! conversation with a wish still to send ([`Model::wished`]). A local mark shows at once and
//! leaves its cursor as the conversation's wish; one drain sends each wish as it is at send
//! time, so Slack ends at the user's last action. A mark all read wish keeps the position of
//! its press, so later messages stay unread; a newer cursor from Slack raises it (another
//! device read further), nothing lowers it. Server values never cancel a wish
//! on its way. One whose call Slack may not have seen (no network, a 5xx, a lost answer) is kept
//! ([`Model::keep_wishes`]): it goes out again with the next mark or connection, unless Slack
//! reports a newer position first. A message newer than it shows as Slack counts it
//! ([`ReadMarks::beside_kept`]). A single mark goes first; the marks of a batch (mark all read, its undo) go `MARK_ALL_SPACING` apart.
//! A fetch that started before a conversation's read state last changed here leaves that
//! state alone (#35): its value may predate the change; the next server value corrects it.

use crate::model::{Model, ReadState};
use crate::view::ts_num;
use slack_store::ConversationRecord;
use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};
use std::sync::Arc;
use tokio::sync::Notify;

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
    /// By conversation, a mark for what its sidebar row showed read when the app reported it in
    /// view: its ts. It outlives scrolling away and leaving, until its second is over or Slack
    /// says anything about the read state.
    pub owed: HashMap<String, String>,
    /// The cursor the user last asked for, by conversation, until Slack took it.
    pub wishes: HashMap<String, String>,
    /// Conversations with a wish, in the order to send them.
    pub queue: VecDeque<String>,
    /// Where each wish came from: a batch's wishes are spaced.
    pub kinds: HashMap<String, Wish>,
    /// The conversations whose wish did not reach Slack.
    pub kept: BTreeSet<String>,
    /// The position a mark unread or an undo moved back from: only a newer one is another
    /// device's.
    was: HashMap<String, String>,
    /// Wakes the drain from its spacing when a single mark comes.
    pub wake: Arc<Notify>,
    /// Told when a wish is dropped or kept, for [`ReadMarks::sending`].
    pub settled: Arc<Notify>,
    /// The drain of the queue runs.
    pub draining: bool,
    /// The last mark all read, while its undo is offered.
    pub all: Option<MarkAll>,
    /// Counts the changes of local read state; a fetch notes it before it starts.
    pub generation: u64,
    /// The `generation` of each conversation's last local read state change.
    touched: HashMap<String, u64>,
}

/// `touched` is cleared past this many conversations: a fetch in flight then may show an
/// older read state until the next server value.
const TOUCHED_MAX: usize = 1024;

impl ReadMarks {
    /// The read state of `channel` changed here: fetches started before now leave it alone.
    pub(crate) fn touch(&mut self, channel: &str) {
        self.generation += 1;
        if self.touched.len() >= TOUCHED_MAX {
            self.touched.clear();
        }
        self.touched.insert(channel.to_string(), self.generation);
    }

    /// The read state of `channel` changed here after a fetch that noted `since` started.
    pub(crate) fn touched_since(&self, channel: &str, since: u64) -> bool {
        self.touched.get(channel).is_some_and(|&g| g > since)
    }

    /// Drops the wish of `channel` (Slack took it, or refused it).
    pub(crate) fn settle(&mut self, channel: &str) {
        self.wishes.remove(channel);
        self.kept.remove(channel);
        self.was.remove(channel);
        self.touch(channel);
        self.settled.notify_one();
    }

    /// Whether a single mark is on its way to Slack.
    pub(crate) fn sending(&self) -> bool {
        let single = |c: &String| self.kinds.get(c).is_some_and(|k| k.single());
        let mut wishes = self.wishes.keys();
        wishes.any(|c| single(c) && !self.kept.contains(c))
    }

    /// The position of `channel` moves back from `from`.
    fn moved_back(&mut self, channel: &str, from: Option<&str>) {
        let Some(from) = from else { return };
        let was = self.was.entry(channel.to_string()).or_default();
        if ts_num(from) > ts_num(was) {
            *was = from.to_string();
        }
    }

    /// What to show of `channel`, whose kept wish made it `shown`, when Slack counts `slack` from
    /// its own position and its newest message is `latest`: one newer than the wish is not read.
    pub(crate) fn beside_kept(
        &self,
        channel: &str,
        shown: ReadState,
        slack: (bool, u32, Option<&str>),
        latest: Option<&str>,
    ) -> ReadState {
        let Some(wish) = self.wishes.get(channel).map(|w| ts_num(w)) else {
            return shown;
        };
        let (unread, mentions, at) = slack;
        if !self.kept.contains(channel) {
            shown
        } else if at.is_some_and(|at| ts_num(at) == wish) {
            // Slack has it: only its answer was lost.
            (unread, mentions, shown.2)
        } else if latest.is_some_and(|l| ts_num(l) > wish) {
            // Marked unread here, it stays so.
            (shown.0 || unread, shown.1.max(mentions), shown.2)
        } else {
            shown
        }
    }

    /// Slack's position `ts` is newer than what the kept wish of `channel` was made from.
    fn outdated(&self, channel: &str, ts: &str) -> bool {
        let after = |other: Option<&String>| other.is_none_or(|o| ts_num(ts) > ts_num(o));
        self.kept.contains(channel)
            && self.wishes.get(channel).is_some_and(|w| after(Some(w)))
            && after(self.was.get(channel))
    }
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Wish {
    Read,
    Unread,
    /// From mark all read: the position at the press, raised by newer server cursors.
    MarkAll,
    Undo,
}

impl Wish {
    /// One conversation's: sent at once.
    fn single(self) -> bool {
        matches!(self, Wish::Read | Wish::Unread)
    }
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
        let from = c.last_read.replace(cursor.clone());
        self.reads.moved_back(channel, from.as_deref());
        c.unread = latest
            .or_else(|| c.latest_ts.clone())
            .is_some_and(|l| ts_num(&l) > ts_num(&cursor));
        for c in self.conversations_mut().filter(|c| c.shows(channel)) {
            c.start_unread(cursor.clone());
        }
        self.reads.held.insert(channel.to_string());
        self.drop_mark(channel);
        self.wish(channel, Wish::Unread)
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

    /// The wish of `channel` as it goes out now: its cursor and kind.
    pub(crate) fn send_wish(&self, channel: &str) -> Option<(String, Wish)> {
        let ts = self.reads.wishes.get(channel)?.clone();
        Some((ts, *self.reads.kinds.get(channel)?))
    }

    /// Slack reports cursor `ts` for `channel`: a mark all read wish older than it moves up to
    /// it and stays queued, so a read on another device is not undone, and a kept wish made from
    /// an older one goes. Returns whether either happened; then the server value shows.
    pub(crate) fn raise_mark_all(&mut self, channel: &str, ts: &str) -> bool {
        let raise = self.would_raise(channel, ts);
        if raise && self.reads.outdated(channel, ts) {
            self.reads.settle(channel);
        } else if raise {
            self.reads
                .wishes
                .insert(channel.to_string(), ts.to_string());
        }
        raise
    }

    /// Whether Slack's cursor `ts` for `channel` beats its wish ([`Model::raise_mark_all`]),
    /// without changing it.
    pub(crate) fn would_raise(&self, channel: &str, ts: &str) -> bool {
        let r = &self.reads;
        let newer = || {
            r.wishes
                .get(channel)
                .is_some_and(|w| ts_num(ts) > ts_num(w))
        };
        r.outdated(channel, ts) || r.kinds.get(channel) == Some(&Wish::MarkAll) && newer()
    }

    /// Applies the cursors of a full sync's `fetched` convs that beat a wish
    /// ([`Model::would_raise`]): the wish and the row take them together, also when the rest of
    /// the sync is not applied (its store write failed).
    pub(crate) fn apply_raises(&mut self, fetched: &[ConversationRecord]) {
        for f in fetched {
            let Some(ts) = f.last_read.as_deref() else {
                continue;
            };
            if !self.raise_mark_all(&f.id, ts) {
                continue;
            }
            self.read_elsewhere(&f.id, Some(ts));
            // Matters only when the store write failed: on success `convs` is replaced next.
            if let Some(c) = self.convs.iter_mut().find(|c| c.id == f.id) {
                (c.unread, c.mentions, c.last_read) = (f.unread, f.mentions, f.last_read.clone());
            }
        }
    }

    /// Makes the local cursor of `channel` its wish and queues it. Returns whether the drain
    /// must start.
    pub(crate) fn wish(&mut self, channel: &str, kind: Wish) -> bool {
        let conv = self.convs.iter().find(|c| c.id == channel);
        let Some(ts) = conv.and_then(|c| c.last_read.clone()) else {
            return false;
        };
        self.reads.touch(channel);
        self.reads.wishes.insert(channel.to_string(), ts);
        self.reads.kept.remove(channel);
        if matches!(kind, Wish::Read | Wish::MarkAll) {
            self.reads.was.remove(channel);
        }
        self.reads.kinds.insert(channel.to_string(), kind);
        if !self.reads.queue.iter().any(|q| q == channel) {
            self.reads.queue.push_back(channel.to_string());
        }
        if kind.single() {
            self.reads.wake.notify_one();
        }
        self.send_kept();
        !std::mem::replace(&mut self.reads.draining, true)
    }

    /// Slack could not be reached: the drain ends, and every wish waits for the next mark or
    /// connection.
    pub(crate) fn keep_wishes(&mut self) {
        let r = &mut self.reads;
        r.kept.extend(r.wishes.keys().cloned());
        r.queue.clear();
        r.draining = false;
        r.settled.notify_one();
    }

    /// Queues the kept wishes again.
    fn send_kept(&mut self) {
        let r = &mut self.reads;
        for channel in &r.kept {
            if !r.queue.contains(channel) {
                r.queue.push_back(channel.clone());
            }
        }
    }

    /// Slack is there again and its positions are applied. Returns whether the drain must start.
    pub(crate) fn resend_wishes(&mut self) -> bool {
        self.send_kept();
        !self.reads.queue.is_empty() && !std::mem::replace(&mut self.reads.draining, true)
    }

    /// What the drain sends next: a single wish first, a batch one only when `spaced` (its
    /// spacing is over).
    pub(crate) fn next_wish(&mut self, spaced: bool) -> Next {
        let r = &mut self.reads;
        r.queue.retain(|c| r.wishes.contains_key(c));
        let single = r
            .queue
            .iter()
            .position(|c| r.kinds.get(c).is_some_and(|k| k.single()));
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

    /// The conversations a mark all read is for, each with where it is read to.
    pub(crate) fn to_mark_all(&self) -> impl Iterator<Item = (String, String)> + '_ {
        self.convs
            .iter()
            .filter(|c| (c.unread || c.mentions > 0) && !self.closed_away(&c.id))
            .filter_map(|c| Some((c.id.clone(), self.read_target(&c.id, None)?)))
    }

    /// Marks every unread conversation in sight read at once (D11; a closed DM stays unread), replacing the last batch. Returns
    /// how many it marked and whether the drain must start.
    pub fn mark_all(&mut self) -> (usize, bool) {
        self.end_bars(|_| true);
        let ids: Vec<_> = self.to_mark_all().collect();
        self.mark_batch(ids)
    }

    /// [`Model::mark_all`] for the conversations the Unreads view takes under `filter`, past
    /// the ones it has loaded too. Limited to sections, only those it shows.
    pub(crate) fn mark_filtered(&mut self, scope: &crate::UnreadScope) -> (usize, bool) {
        // A section gone since the press marks nothing: never more than was shown.
        let sections = &scope.sections;
        let members = (!sections.is_empty()).then(|| self.conversations_in(sections));
        let listed = |id: &str| self.views.unreads.iter().any(|g| g.channel == id);
        let taken = |id: &str| {
            members
                .as_ref()
                .is_none_or(|m| m.contains(id) && listed(id))
        };
        let ids: Vec<_> = self
            .convs
            .iter()
            .filter(|c| self.draws_unread(c) && scope.filter.matches(c))
            .filter(|c| taken(&c.id))
            .filter_map(|c| Some((c.id.clone(), self.read_target(&c.id, None)?)))
            .collect();
        self.end_bars(|channel| ids.iter().any(|(id, _)| id == channel));
        self.mark_batch(ids)
    }

    fn mark_batch(&mut self, ids: Vec<(String, String)>) -> (usize, bool) {
        let mut entries = Vec::new();
        let mut start = false;
        for (channel, ts) in ids {
            let Some(before) = self.mark(&channel, &ts) else {
                continue;
            };
            self.reads.held.remove(&channel);
            self.drop_mark(&channel);
            start |= self.wish(&channel, Wish::MarkAll);
            let after = self.reads.wishes.get(&channel).cloned();
            entries.push((channel, before, after));
        }
        let n = entries.len();
        if n > 0 {
            self.reads.all = Some(MarkAll { entries });
        }
        (n, start)
    }

    /// Ends the last mark all read: each conversation whose cursor is still
    /// the one it set goes back, and its old cursor becomes the wish (none: no wish). `None`
    /// when there is nothing to undo; else the conversations put back and whether the drain
    /// must start.
    pub fn undo_mark_all(&mut self) -> Option<(Vec<String>, bool)> {
        let all = self.reads.all.take()?;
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
            self.reads.touch(&channel);
            self.reads.moved_back(&channel, after.as_deref());
            self.reads.owed.remove(&channel);
            if c.last_read.is_some() {
                start |= self.wish(&channel, Wish::Undo);
            } else {
                self.reads.settle(&channel);
            }
            restored.push(channel);
        }
        Some((restored, start))
    }
}
