//! What a reconnect brings the listed threads: the replies of the gap, in place.

use super::{Kind, Load, Threads, has, thread_entry};
use crate::model::Model;
use crate::view::ts_num;
use slack_store::MessageRecord;

/// A page: more than that many are not kept by name.
const UNLISTED_CAP: usize = 20;

/// The unread threads a gap answer named and the list does not hold: (channel, root ts, newest
/// reply ts).
#[derive(Default)]
pub(crate) struct Unlisted(Vec<(String, String, String)>);

impl Unlisted {
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn clear(&mut self) {
        self.0.clear();
    }

    /// Keeps the thread. False when another one had to go for it.
    fn add(&mut self, channel: &str, root: &str, newest: String) -> bool {
        self.remove(channel, root);
        self.0.push((channel.into(), root.into(), newest));
        let fits = self.0.len() <= UNLISTED_CAP;
        if !fits {
            self.0.remove(0);
        }
        fits
    }

    /// The thread is listed, read or gone, or `root` is its deleted newest reply. Returns whether
    /// it was kept.
    pub fn remove(&mut self, channel: &str, root: &str) -> bool {
        let before = self.0.len();
        self.0
            .retain(|(c, r, newest)| c != channel || (r != root && newest != root));
        self.0.len() != before
    }

    /// Read up to `upto`, `None`: to its end. Returns whether that was all of a kept thread.
    pub fn read(&mut self, channel: &str, root: &str, upto: Option<&str>) -> bool {
        let before = self.0.len();
        let all = |newest: &str| upto.is_none_or(|u| ts_num(u) >= ts_num(newest));
        self.0
            .retain(|(c, r, newest)| c != channel || r != root || !all(newest));
        self.0.len() != before
    }

    /// A reply of someone else came in.
    pub fn replied(&mut self, channel: &str, root: &str, ts: &str) {
        let kept = self.0.iter_mut();
        for (_, _, newest) in kept.filter(|(c, r, _)| c == channel && r == root) {
            if ts_num(ts) > ts_num(newest) {
                *newest = ts.into();
            }
        }
    }

    pub fn left(&mut self, channel: &str) {
        self.0.retain(|(c, _, _)| c != channel);
    }
}

/// One thread of the first page, asked again.
pub(crate) struct GapThread {
    pub channel: String,
    pub root: MessageRecord,
    /// Its newest replies, oldest first.
    pub replies: Vec<MessageRecord>,
    /// Where it is read up to, when Slack says.
    pub read: Option<String>,
}

impl Model {
    /// Answer `id`, the first page asked again after a reconnect, landed. Each listed thread on
    /// it takes what it lacks; the list keeps its order and its threads. What an item shows
    /// stays, and a mark only moves forward. An unread thread on it that is not listed is kept by
    /// name, which keeps the Threads row bold.
    pub(crate) fn threads_gap(&mut self, id: u64, page: Vec<GapThread>) {
        let load = self.views.threads.take_load(id);
        let listed = &self.views.threads;
        let had = !listed.unplaced || listed.any_bold();
        for t in page {
            let (channel, root) = (t.channel.as_str(), t.root.ts.as_str());
            let open = self.front_conv().and_then(|c| c.thread.as_ref());
            let open = open.is_some_and(|o| o.is(channel, root));
            if self.views.threads.entry(channel, root).is_none() {
                let newest = self.unread_unlisted(&load, &t).filter(|_| !open);
                let threads = &mut self.views.threads;
                match newest {
                    Some(ts) => threads.others_unread |= !threads.unlisted.add(channel, root, ts),
                    None => drop(threads.unlisted.remove(channel, root)),
                }
                continue;
            }
            let same = |r: &&MessageRecord| {
                !self.moved_on(&load, channel, &r.ts) && !has(&load.removed, channel, &r.ts)
            };
            let fresh_root = Some(&t.root).filter(same);
            let fresh: Vec<&MessageRecord> = t.replies.iter().filter(same).collect();
            let me = self.self_id.as_deref();
            let marked = (load.read.iter()).any(|(c, r, _)| c == channel && r == root);
            let threads: &mut Threads = &mut self.views.threads;
            let Some(i) = threads.slot(channel, root) else {
                continue;
            };
            let e = &mut threads.items[i];
            // Unknown replies from before the first shown one stay hidden.
            let floor = e.msgs.get(1).map_or(ts_num(root), |m| ts_num(&m.ts));
            for r in fresh_root.iter().chain(&fresh) {
                e.msgs.update(&r.ts, |m| *m = (*r).clone());
            }
            if let Some(r) = fresh_root {
                e.state.counted(r.reply_count);
                e.root_gone &= r.subtype.as_deref() != Some("tombstone");
            }
            if let Some(read) = t.read.as_deref().filter(|_| !marked)
                && ts_num(read) > ts_num(e.state.read())
            {
                e.state.read_to(read);
            }
            for r in fresh {
                let e = &mut threads.items[i];
                if ts_num(&r.ts) <= floor || e.state.knows(&r.ts) {
                    continue;
                }
                let mine = me.is_some() && r.user.as_deref() == me;
                let kind = match mine {
                    true => Kind::Mine,
                    false if open => Kind::Seen,
                    false => Kind::Theirs,
                };
                e.state.arrive(&r.ts, kind);
                threads.show(i, r.clone());
            }
        }
        let threads = &mut self.views.threads;
        // The thread the counts meant is named now.
        threads.others_unread &= !threads.unplaced || threads.unlisted.is_empty();
        threads.place_others(had);
        self.views.touch();
    }

    /// The newest reply of `t`, which the list does not hold, when you have not read it.
    fn unread_unlisted(&self, load: &Load, t: &GapThread) -> Option<String> {
        let (channel, root) = (t.channel.as_str(), t.root.ts.as_str());
        let gone = |ts: &str| has(&load.removed, channel, ts);
        if gone(root) {
            return None;
        }
        let replies = t.replies.iter().filter(|r| !gone(&r.ts)).cloned();
        let mut e = thread_entry(
            channel.into(),
            t.root.clone(),
            replies.collect(),
            t.read.clone(),
            self.self_id.as_deref(),
        );
        for (_, _, read) in (load.read.iter()).filter(|(c, r, _)| c == channel && r == root) {
            let read = read.as_deref().unwrap_or(e.latest()).to_string();
            e.state.read_to(&read);
        }
        e.state.bold().then(|| e.latest().to_string())
    }
}
