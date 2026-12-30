//! What a reconnect brings the listed threads: the replies of the gap, in place.

use super::{Kind, Threads, has};
use crate::model::Model;
use crate::view::ts_num;
use slack_store::MessageRecord;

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
    /// stays, and a mark only moves forward.
    pub(crate) fn threads_gap(&mut self, id: u64, page: Vec<GapThread>) {
        let load = self.views.threads.take_load(id);
        let listed = &self.views.threads;
        let had = !listed.unplaced || listed.any_bold();
        for t in page {
            let (channel, root) = (t.channel.as_str(), t.root.ts.as_str());
            if self.views.threads.entry(channel, root).is_none() {
                continue;
            }
            let open = self.front_conv().and_then(|c| c.thread.as_ref());
            let open = open.is_some_and(|o| o.is(channel, root));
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
        self.views.threads.place_others(had);
        self.views.touch();
    }
}
