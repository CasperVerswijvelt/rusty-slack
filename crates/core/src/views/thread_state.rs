//! What the Threads list knows of one thread, apart from its messages.

use crate::view::ts_num;

/// Replies an item shows when its page lands.
const FIRST_SHOWN: usize = 2;
/// Most replies an item shows as new ones arrive: then its oldest counts as hidden.
const MOST_SHOWN: usize = 20;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Kind {
    Theirs,
    /// Theirs, seen as it came: not unread, until the thread is marked from before it.
    Seen,
    /// Yours: never unread.
    Mine,
}

#[derive(Clone, Debug)]
struct Reply {
    ts: String,
    kind: Kind,
}

/// A reply that was deleted, or whose delete was asked: gone here either way.
#[derive(Clone, Debug)]
struct Removed {
    reply: Reply,
    /// The item showed it.
    shown: bool,
    /// `had` counts it. An answer that does not have it does not.
    counted: bool,
}

/// What a listed thread knows. Everything said of it is worked out from this:
/// - unread: the known replies after `read`, but for the seen and your own;
/// - hidden: `had` without the removed ones it counts, or Slack's `count` when lower, minus the
///   shown ones;
/// - latest: the newest known reply, never a removed one;
/// - bold: an unread reply Slack's counts did not leave out.
///
/// `had` minus `count` is how many Slack counted out, so no removal needs to say whether it was.
#[derive(Clone, Debug, Default)]
pub(super) struct ThreadState {
    /// Slack's count of the replies.
    count: u32,
    /// The replies Slack ever counted: each rise of `count` adds to it, a fall does not.
    had: u32,
    /// The known replies, oldest first. The item shows the last `shown`.
    replies: Vec<Reply>,
    shown: usize,
    removed: Vec<Removed>,
    /// The mark: the ts it is read up to.
    read: String,
    /// The latest reply when Slack's counts said that no thread is unread.
    left_out: Option<String>,
}

impl ThreadState {
    /// From an answer: the count, its newest replies (oldest first) and the mark.
    pub fn new(count: u32, replies: Vec<(String, Kind)>, read: String) -> Self {
        let replies: Vec<_> = (replies.into_iter())
            .map(|(ts, kind)| Reply { ts, kind })
            .collect();
        ThreadState {
            count,
            had: count,
            shown: replies.len().min(FIRST_SHOWN),
            replies,
            read,
            ..Self::default()
        }
    }

    pub fn count(&self) -> u32 {
        self.count
    }

    pub fn read(&self) -> &str {
        &self.read
    }

    pub fn latest(&self) -> Option<&str> {
        self.replies.last().map(|r| r.ts.as_str())
    }

    pub fn hidden(&self) -> u32 {
        let left = self.had.saturating_sub(self.removed_counted());
        left.min(self.count).saturating_sub(self.shown as u32)
    }

    fn removed_counted(&self) -> u32 {
        self.removed.iter().filter(|r| r.counted).count() as u32
    }

    fn unread_after(&self, ts: &str) -> usize {
        let from = ts_num(ts).max(ts_num(&self.read));
        let new = |r: &&Reply| r.kind == Kind::Theirs && ts_num(&r.ts) > from;
        self.replies.iter().filter(new).count()
    }

    pub fn unread(&self) -> u32 {
        self.unread_after(&self.read) as u32
    }

    /// Whether it makes the Threads row bold.
    pub fn bold(&self) -> bool {
        self.unread_after(self.left_out.as_ref().unwrap_or(&self.read)) > 0
    }

    pub fn knows(&self, ts: &str) -> bool {
        self.replies.iter().any(|r| r.ts == ts)
    }

    pub fn removed(&self, ts: &str) -> bool {
        self.removed.iter().any(|r| r.reply.ts == ts)
    }

    pub fn shows(&self, ts: &str) -> bool {
        self.replies[self.older()..].iter().any(|r| r.ts == ts)
    }

    /// How many known replies the item does not show.
    fn older(&self) -> usize {
        self.replies.len() - self.shown
    }

    fn insert(&mut self, reply: Reply, at: usize, show: bool) {
        self.replies.insert(at, reply);
        self.shown = (self.shown + usize::from(show)).min(MOST_SHOWN);
    }

    fn place(&self, ts: &str) -> usize {
        let key = ts_num(ts);
        self.replies.partition_point(|r| ts_num(&r.ts) < key)
    }

    /// Reply `ts` came in. One that is known or removed changes nothing.
    pub fn arrive(&mut self, ts: &str, kind: Kind) {
        if self.knows(ts) || self.removed(ts) {
            return;
        }
        let (at, older) = (self.place(ts), self.older());
        // Before the first shown one there may be others the item hides.
        let next = at > 0 || self.shown == 0 || self.hidden() == 0;
        let ts = ts.to_string();
        self.insert(Reply { ts, kind }, at, at > older || at == older && next);
    }

    /// You are about to delete one: what Slack counted out before was a reply not known here.
    pub fn settle(&mut self) {
        self.had = self.had.min(self.count + self.removed_counted());
    }

    /// Reply `ts` was deleted, or its delete was asked.
    pub fn remove(&mut self, ts: &str) {
        let Some(at) = self.replies.iter().position(|r| r.ts == ts) else {
            return;
        };
        let shown = at >= self.older();
        self.shown -= usize::from(shown);
        let reply = self.replies.remove(at);
        if !self.removed(ts) {
            let counted = true;
            self.removed.push(Removed {
                reply,
                shown,
                counted,
            });
        }
    }

    /// The delete of `ts` was refused.
    pub fn put_back(&mut self, ts: &str) {
        if let Some(i) = self.removed.iter().position(|r| r.reply.ts == ts) {
            let Removed { reply, shown, .. } = self.removed.remove(i);
            let (at, older) = (self.place(ts), self.older());
            self.insert(reply, at, at > older || at == older && shown);
        }
    }

    /// The root has `count` now.
    pub fn counted(&mut self, count: u32) {
        self.had += count.saturating_sub(self.count);
        self.count = count;
    }

    /// You read it up to `ts`, or that is undone.
    pub fn read_to(&mut self, ts: &str) {
        self.read = ts.to_string();
    }

    /// Slack said that it is read up to `ts`: what comes after is unread, seen or not.
    pub fn mark(&mut self, ts: &str) {
        self.read_to(ts);
        self.left_out = None;
        let removed = self.removed.iter_mut().map(|r| &mut r.reply);
        for r in self.replies.iter_mut().chain(removed) {
            if r.kind == Kind::Seen && ts_num(&r.ts) > ts_num(ts) {
                r.kind = Kind::Theirs;
            }
        }
    }

    /// Slack's counts said that no thread is unread.
    pub fn leave_out(&mut self) {
        let removed = self.removed.iter().map(|r| &r.reply);
        let newest = (self.replies.iter().chain(removed)).max_by_key(|r| ts_num(&r.ts));
        self.left_out = newest.map(|r| r.ts.clone());
    }

    /// Brings `self`, an answer, up to date with what happened since it was asked for: `was` is
    /// what the list knew, `count` that of the loaded root when it changed, `arrived` the
    /// replies that came (oldest first) and `gone` says which were deleted.
    pub fn catch_up(
        &mut self,
        was: Option<&ThreadState>,
        count: Option<u32>,
        arrived: &[(&str, Kind)],
        gone: impl Fn(&str) -> bool,
    ) {
        let latest = self.latest().map(ts_num);
        let first = self.replies.first().map(|r| ts_num(&r.ts));
        let more = self.count as usize > self.replies.len();
        self.removed = was.map(|w| w.removed.clone()).unwrap_or_default();
        for r in &mut self.removed {
            if count.is_none() {
                r.counted = self.replies.iter().any(|k| k.ts == r.reply.ts);
            }
            // Put back before the answer's replies, it would leave a gap after it.
            r.shown &= Some(ts_num(&r.reply.ts)) >= first;
        }
        for (ts, kind) in arrived {
            if let Some(r) = self.replies.iter_mut().find(|r| r.ts == *ts) {
                r.kind = *kind;
            } else if Some(ts_num(ts)) > latest {
                self.had += 1;
                self.arrive(ts, *kind);
            } else if more && Some(ts_num(ts)) < first && !gone(ts) {
                // Too old for the answer to name it.
                self.arrive(ts, *kind);
            }
        }
        let all: Vec<_> = self.replies.iter().map(|r| r.ts.clone()).collect();
        for ts in &all {
            if gone(ts) || self.removed(ts) {
                self.remove(ts);
            }
        }
        match (count, was) {
            (Some(count), Some(was)) => {
                // Slack counted out one that `was` did not know, or is about to.
                for r in &mut self.removed {
                    r.counted &= was.removed(&r.reply.ts);
                }
                (self.had, self.count) = (was.had, was.count);
                self.counted(count);
            }
            (Some(count), None) => {
                self.had = self.had.max(count);
                self.count = count;
            }
            (None, _) => self.count = self.had,
        }
    }

    /// An answer with the whole thread has only the replies `has` knows. `count`: that of its
    /// root, unless the loaded one is newer. One it lacks is dropped, not noted as removed: the
    /// answer may be from before it.
    pub fn fetched(&mut self, count: Option<u32>, has: impl Fn(&str) -> bool) {
        let shown = &self.replies[self.older()..];
        self.shown -= shown.iter().filter(|r| !has(&r.ts)).count();
        self.replies.retain(|r| has(&r.ts));
        if let Some(count) = count {
            for r in &mut self.removed {
                r.counted = has(&r.reply.ts);
            }
            (self.had, self.count) = (count, count);
        }
    }
}

#[cfg(test)]
mod tests;
