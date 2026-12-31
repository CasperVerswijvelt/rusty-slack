//! The threads of the Threads view: what the list holds and how a change of a message reaches it.
//! A listed row is one more loaded copy of its message; [`crate::model::Model`] asks here for a
//! thread that is not on the list too, which is one map lookup.

use super::thread_state::{Kind, ThreadState};
use super::{ThreadItem, ThreadList, ViewKind, ViewStatus, Views};
use crate::ComposerBar;
use crate::model::{Model, Names, insert_sorted, last_own, local_rows};
use crate::rows::Messages;
use crate::view::{ChannelKind, RowContext, broadcast_label, title, ts_num};
use crate::view_sidebar::channel_row;
use slack_store::MessageRecord;
use std::collections::HashMap;

mod gap;
pub(crate) use gap::GapThread;
use gap::Unlisted;

/// Where an entry goes: unread first, then the newest reply first.
type Rank = (bool, (i64, u32));

#[derive(Default)]
pub(crate) struct Threads {
    pub state: ViewStatus,
    pub items: Vec<ThreadEntry>,
    pub has_more: bool,
    pub loading_more: bool,
    /// The `latest_reply` of the last thread of Slack's last page: the next page's `current_ts`.
    pub cursor: Option<String>,
    /// Numbers first-page loads: a page for an older one is dropped.
    pub seq: u64,
    /// The item each root and shown reply is in, by channel, then ts.
    at: HashMap<String, HashMap<String, usize>>,
    /// The answers on their way that will change the list.
    loads: Vec<Load>,
    /// The (channel, root) of the item whose reply box is open.
    card: Option<(String, String)>,
    /// Slack's counts said that a thread is unread while no item was.
    pub others_unread: bool,
    /// Slack's counts set `others_unread` and no answer has looked for that thread here yet.
    pub(super) unplaced: bool,
    pub(super) unlisted: Unlisted,
}

pub(crate) struct ThreadEntry {
    pub channel: String,
    pub root_ts: String,
    pub(super) state: ThreadState,
    /// The root, then the replies `state` shows, oldest first.
    pub msgs: Messages,
    /// Set as the page lands: nothing that happens later moves an item on screen.
    rank: Rank,
    /// The root was deleted: the item is left out until it comes back, or its tombstone does.
    root_gone: bool,
}

/// What happened while an answer was on its way: it may be older than this.
#[derive(Default)]
struct Load {
    id: u64,
    /// (channel, ts).
    changed: Vec<(String, String)>,
    removed: Vec<(String, String)>,
    arrived: Vec<(MessageRecord, Kind)>,
    /// (channel, root, last_read).
    read: Vec<(String, String, Option<String>)>,
}

fn has(list: &[(String, String)], channel: &str, ts: &str) -> bool {
    list.iter().any(|(c, t)| c == channel && t == ts)
}

/// The root of `rec`, a reply.
fn root_of(rec: &MessageRecord) -> Option<&str> {
    rec.thread_ts.as_deref().filter(|t| *t != rec.ts)
}

/// A thread entry from the root and its newest replies (any order), read up to `read`; `None`:
/// all of it.
pub(crate) fn thread_entry(
    channel: String,
    root: MessageRecord,
    mut replies: Vec<MessageRecord>,
    read: Option<String>,
    me: Option<&str>,
) -> ThreadEntry {
    replies.sort_by_key(|m| ts_num(&m.ts));
    replies.dedup_by(|a, b| a.ts == b.ts);
    let known = replies.iter().map(|m| {
        let mine = me.is_some() && m.user.as_deref() == me;
        (m.ts.clone(), if mine { Kind::Mine } else { Kind::Theirs })
    });
    let read = read
        .or_else(|| replies.last().map(|m| m.ts.clone()))
        .unwrap_or_else(|| root.ts.clone());
    let state = ThreadState::new(root.reply_count, known.collect(), read);
    let mut e = ThreadEntry {
        channel,
        root_ts: root.ts.clone(),
        state,
        msgs: std::iter::once(root)
            .chain(replies)
            .collect::<Vec<_>>()
            .into(),
        rank: Rank::default(),
        root_gone: false,
    };
    e.trim();
    e
}

impl ThreadEntry {
    /// The newest reply's ts, as far as known.
    fn latest(&self) -> &str {
        let root = self.msgs.first().and_then(|r| r.latest_reply.as_deref());
        let left = root.filter(|ts| !self.state.removed(ts));
        self.state.latest().or(left).unwrap_or(&self.root_ts)
    }

    /// Drops the replies the item does not show any more; returns their ts.
    fn trim(&mut self) -> Vec<String> {
        let mut out = Vec::new();
        while let Some(at) = (self.msgs.iter().skip(1)).position(|m| !self.state.shows(&m.ts)) {
            out.push(self.msgs.remove(at + 1).ts);
        }
        out
    }
}

impl Threads {
    fn slot(&self, channel: &str, ts: &str) -> Option<usize> {
        self.at.get(channel)?.get(ts).copied()
    }

    fn entry(&self, channel: &str, root: &str) -> Option<&ThreadEntry> {
        let e = self.items.get(self.slot(channel, root)?)?;
        (e.root_ts == root).then_some(e)
    }

    fn entry_mut(&mut self, channel: &str, root: &str) -> Option<&mut ThreadEntry> {
        let i = self.slot(channel, root)?;
        self.items.get_mut(i).filter(|e| e.root_ts == root)
    }

    /// The listed copy of message `ts`.
    pub fn copy(&self, channel: &str, ts: &str) -> Option<&MessageRecord> {
        let e = self.items.get(self.slot(channel, ts)?)?;
        let gone = e.root_gone && e.root_ts == ts;
        e.msgs.iter().find(|m| m.ts == ts && !gone)
    }

    /// Every message the list shows.
    pub fn records(&self) -> impl Iterator<Item = &MessageRecord> {
        self.items.iter().flat_map(|e| e.msgs.iter())
    }

    /// Adds a page. A thread listed already stays as it is: it followed every change since.
    fn add(&mut self, page: Vec<ThreadEntry>) {
        for e in page {
            self.unlisted.remove(&e.channel, &e.root_ts);
            if self.entry(&e.channel, &e.root_ts).is_none() {
                self.items.push(e);
            }
        }
        self.items.sort_by_key(|e| std::cmp::Reverse(e.rank));
        self.at.clear();
        for (i, e) in self.items.iter().enumerate() {
            let at = self.at.entry(e.channel.clone()).or_default();
            at.extend(e.msgs.iter().map(|m| (m.ts.clone(), i)));
        }
    }

    /// Reply `rec` joined the state of item `i`: it shows, if there.
    fn show(&mut self, i: usize, rec: MessageRecord) {
        let e = &mut self.items[i];
        if e.state.shows(&rec.ts) {
            let at = self.at.entry(rec.channel.clone()).or_default();
            at.insert(rec.ts.clone(), i);
            insert_sorted(&mut e.msgs, rec);
        }
        self.trim(i);
    }

    fn trim(&mut self, i: usize) {
        let e = &mut self.items[i];
        for ts in e.trim() {
            self.at.get_mut(&e.channel).and_then(|at| at.remove(&ts));
        }
    }

    fn update(&mut self, channel: &str, ts: &str, f: &mut impl FnMut(&mut MessageRecord)) -> bool {
        let arrived = self.loads.iter_mut().flat_map(|l| &mut l.arrived);
        for (r, _) in arrived.filter(|(r, _)| r.channel == channel && r.ts == ts) {
            f(r);
        }
        let Some(i) = self.slot(channel, ts) else {
            return false;
        };
        let e = &mut self.items[i];
        e.msgs.update(ts, f);
        e.state.counted(e.msgs[0].reply_count);
        if e.msgs[0].subtype.as_deref() == Some("tombstone") {
            e.root_gone = false;
        }
        !(e.root_gone && e.root_ts == ts)
    }

    /// `None`: not listed. A known reply the item does not show has no copy to return.
    fn remove(&mut self, channel: &str, ts: &str) -> Option<Option<MessageRecord>> {
        for l in &mut self.loads {
            l.removed.push((channel.into(), ts.into()));
        }
        let known = |e: &ThreadEntry| e.channel == channel && e.state.knows(ts);
        let i = (self.slot(channel, ts)).or_else(|| self.items.iter().position(known))?;
        let e = &mut self.items[i];
        if e.root_ts == ts {
            let was_gone = std::mem::replace(&mut e.root_gone, true);
            return (!was_gone).then(|| e.msgs.first().cloned());
        }
        let rec = e.msgs.iter().find(|m| m.ts == ts).cloned();
        e.state.remove(ts);
        self.trim(i);
        Some(rec)
    }

    /// Your delete of a message of `channel` begins.
    pub fn deleting(&mut self, channel: &str) {
        let items = self.items.iter_mut().filter(|e| e.channel == channel);
        items.for_each(|e| e.state.settle());
    }

    /// Puts back a message [`Threads::remove`] took.
    fn restore(&mut self, rec: &MessageRecord) {
        for l in &mut self.loads {
            l.removed.retain(|(c, t)| *c != rec.channel || *t != rec.ts);
            l.changed.push((rec.channel.clone(), rec.ts.clone()));
        }
        let root = root_of(rec).unwrap_or(&rec.ts);
        let Some(i) = self.slot(&rec.channel, root) else {
            return;
        };
        let e = &mut self.items[i];
        if root == rec.ts {
            e.root_gone = false;
            e.msgs.update(root, |m| {
                // Replies may have come and gone since.
                *m = MessageRecord {
                    reply_count: m.reply_count,
                    latest_reply: m.latest_reply.take(),
                    reply_users: std::mem::take(&mut m.reply_users),
                    ..rec.clone()
                }
            });
        } else {
            e.state.put_back(&rec.ts);
            self.show(i, rec.clone());
        }
    }

    /// A reply came in, or yours was posted. Returns whether what shows changed: its thread is
    /// listed, or was kept by name and is read by this.
    fn arrived(&mut self, rec: &MessageRecord, kind: Kind) -> bool {
        let Some(root) = root_of(rec) else {
            return false;
        };
        for l in &mut self.loads {
            l.arrived
                .retain(|(r, _)| r.channel != rec.channel || r.ts != rec.ts);
            l.arrived.push((rec.clone(), kind));
        }
        let Some(i) = self.slot(&rec.channel, root) else {
            match kind {
                Kind::Theirs => self.unlisted.replied(&rec.channel, root, &rec.ts),
                Kind::Seen => return self.unlisted.read(&rec.channel, root, Some(&rec.ts)),
                Kind::Mine => {}
            }
            return false;
        };
        self.items[i].state.arrive(&rec.ts, kind);
        self.show(i, rec.clone());
        true
    }

    fn begin(&mut self, id: u64) {
        self.loads.push(Load {
            id,
            ..Load::default()
        });
    }

    /// Answer `id` is not waited for any more.
    pub fn end(&mut self, id: u64) {
        self.loads.retain(|l| l.id != id);
    }

    fn take_load(&mut self, id: u64) -> Load {
        let at = self.loads.iter().position(|l| l.id == id);
        at.map(|at| self.loads.swap_remove(at)).unwrap_or_default()
    }

    /// Notes a change of message `ts` for the answers on their way.
    fn note_changed(&mut self, channel: &str, ts: &str) {
        for l in &mut self.loads {
            l.changed.push((channel.into(), ts.into()));
        }
    }

    fn note_read(&mut self, channel: &str, root: &str, last_read: Option<&str>) {
        for l in &mut self.loads {
            let read = last_read.map(str::to_string);
            l.read.push((channel.into(), root.into(), read));
        }
    }

    pub(super) fn any_bold(&self) -> bool {
        self.items.iter().any(|e| e.state.bold())
    }

    /// An answer is in. Slack's counts meant a listed thread it made unread where none was
    /// (`had`: one was, or the counts were placed before), or one of this list read since:
    /// then no other is unread. Without more threads there is no other at all.
    pub(super) fn place_others(&mut self, had: bool) {
        self.others_unread &= self.has_more && (had || !self.any_bold());
        self.unplaced = false;
    }
}

impl Views {
    /// The Threads row is bold while a listed thread is unread, or Slack counted another one.
    pub fn threads_bold(&self) -> bool {
        let t = &self.threads;
        t.others_unread || !t.unlisted.is_empty() || t.any_bold()
    }

    /// You are out of `channel`: none of its threads is kept by name.
    pub(crate) fn leave_threads(&mut self, channel: &str) {
        self.threads.unlisted.left(channel);
        self.touch();
    }

    /// Thread `thread_ts` of `channel` was marked read up to `last_read` (elsewhere too):
    /// its Threads item and the Threads row follow. Returns whether the view changed.
    pub fn thread_marked(
        &mut self,
        channel: &str,
        thread_ts: &str,
        last_read: Option<&str>,
    ) -> bool {
        let listed = self.threads.entry(channel, thread_ts);
        let last_read = last_read.or_else(|| listed.map(|e| e.latest()));
        let last_read = last_read.map(str::to_string);
        self.threads
            .note_read(channel, thread_ts, last_read.as_deref());
        // What came before the mark and after its place is unread, seen or not.
        for (r, kind) in self.threads.loads.iter_mut().flat_map(|l| &mut l.arrived) {
            let after = last_read
                .as_ref()
                .is_some_and(|l| ts_num(&r.ts) > ts_num(l));
            if *kind == Kind::Seen && after && r.channel == channel && root_of(r) == Some(thread_ts)
            {
                *kind = Kind::Theirs;
            }
        }
        let unlisted = (self.threads.unlisted).read(channel, thread_ts, last_read.as_deref());
        if unlisted {
            self.touch();
        }
        let e = self.threads.entry_mut(channel, thread_ts);
        let (Some(e), Some(last_read)) = (e, last_read) else {
            return unlisted;
        };
        let before = (e.state.unread(), e.state.bold());
        e.state.mark(&last_read);
        let changed = (e.state.unread(), e.state.bold()) != before;
        if changed {
            self.touch();
        }
        changed
    }

    /// You read listed thread `root` up to `upto`, or to its end. Returns the ts to mark it at
    /// and where it was read up to, for a refusal; `None` when it is not listed as unread.
    pub fn read_thread(
        &mut self,
        channel: &str,
        root: &str,
        upto: Option<&str>,
    ) -> Option<(String, String)> {
        // One kept by name gets no call.
        if self.threads.unlisted.read(channel, root, upto) {
            self.touch();
        }
        let e = self.threads.entry_mut(channel, root)?;
        if e.state.unread() == 0 {
            return None;
        }
        let upto = upto.unwrap_or(e.latest()).to_string();
        let before = e.state.read().to_string();
        e.state.read_to(&upto);
        self.threads.note_read(channel, root, Some(&upto));
        self.touch();
        Some((upto, before))
    }

    /// Slack did not take the mark of [`Views::read_thread`] at `upto`.
    pub fn thread_not_read(&mut self, channel: &str, root: &str, upto: &str, before: String) {
        for l in &mut self.threads.loads {
            l.read
                .retain(|(c, r, read)| c != channel || r != root || read.as_deref() != Some(upto));
        }
        if let Some(e) = self.threads.entry_mut(channel, root)
            && e.state.read() == upto
        {
            e.state.read_to(&before);
            self.touch();
        }
    }

    pub fn update_listed(
        &mut self,
        channel: &str,
        ts: &str,
        f: &mut impl FnMut(&mut MessageRecord),
    ) -> bool {
        let found = self.threads.update(channel, ts, f);
        if found {
            self.touch();
        }
        found
    }

    /// Notes for the answers on their way that a loaded copy of message `ts` changed.
    pub fn note_changed(&mut self, channel: &str, ts: &str) {
        self.threads.note_changed(channel, ts);
    }

    pub fn redraw_listed(&mut self, channel: &str, ts: &str) {
        if let Some(i) = self.threads.slot(channel, ts) {
            self.threads.items[i].msgs.redraw(ts);
            self.touch();
        }
    }

    pub fn remove_listed(&mut self, channel: &str, ts: &str) -> Option<MessageRecord> {
        // The Threads row changes with a kept thread too, which no item shows.
        if self.threads.unlisted.remove(channel, ts) {
            self.touch();
        }
        let rec = self.threads.remove(channel, ts)?;
        self.touch();
        rec
    }

    pub fn restore_listed(&mut self, rec: &MessageRecord) {
        self.threads.restore(rec);
        self.touch();
    }

    /// File `id` was deleted.
    pub fn file_gone_listed(&mut self, id: &str) {
        for e in &mut self.threads.items {
            for ts in e.msgs.with_file(id) {
                e.msgs.update(&ts, |m| {
                    m.files.retain(|f| f.id != id);
                    m.files_deleted = true;
                });
            }
        }
    }

    /// The reply box of the item of thread `root` is open; `None`: none is.
    pub fn set_card(&mut self, card: Option<(String, String)>) {
        self.threads.card = card;
    }

    /// The box of thread `root` closed.
    pub fn close_card(&mut self, channel: &str, root: &str) {
        let is = |c: &mut (String, String)| c.0 == channel && c.1 == root;
        self.threads.card.take_if(is);
    }

    /// The (channel, root) of the item whose reply box is on screen.
    pub fn card(&self) -> Option<(&str, &str)> {
        let (channel, root) = self.threads.card.as_ref()?;
        let listed = self.threads.entry(channel, root)?;
        let shown = self.shown == Some(ViewKind::Threads) && !listed.root_gone;
        shown.then_some((channel, root))
    }
}

/// What the built items depend on besides their messages.
#[derive(Default, PartialEq)]
pub(super) struct ThreadsKey {
    pins: u64,
    /// The replies being sent: (id, failed, whether the message itself shows already).
    sends: Vec<(u64, bool, bool)>,
    boxes: HashMap<String, ReplyBox>,
}

/// Whether you can write in a channel's threads.
#[derive(Clone, Default, PartialEq)]
struct ReplyBox {
    bar: Option<ComposerBar>,
    can_reply: bool,
}

impl Model {
    /// A reply that arrived live, or your own post, for the list.
    pub(crate) fn listed_arrived(&mut self, rec: &MessageRecord) {
        let Some(root) = root_of(rec) else { return };
        let mine = rec.user.is_some() && rec.user == self.self_id;
        // Only the window in front reads.
        let open = || {
            let thread = self.front_conv().and_then(|c| c.thread.as_ref());
            thread.is_some_and(|t| t.is(&rec.channel, root))
        };
        let kind = match mine {
            true => Kind::Mine,
            false if open() => Kind::Seen,
            false => Kind::Theirs,
        };
        if self.views.threads.arrived(rec, kind) {
            self.views.touch();
        }
    }

    /// Whether the list alone holds message `ts`: the cache then must not get it, as it may lack
    /// what lies around it.
    pub(crate) fn only_listed(&self, channel: &str, ts: &str) -> bool {
        self.open_copies(channel, ts).next().is_none()
            && self.views.threads.copy(channel, ts).is_some()
    }

    /// A page of the list is asked for: returns its id for [`Model::threads_page`].
    pub(crate) fn begin_threads(&mut self) -> u64 {
        self.next_fetch += 1;
        self.views.threads.begin(self.next_fetch);
        self.next_fetch
    }

    /// The thread pane's fetch `id` of `root` began: a listed thread takes its answer too.
    pub(crate) fn listed_fetch(&mut self, channel: &str, root: &str, id: u64) {
        if self.views.threads.entry(channel, root).is_some() {
            self.views.threads.begin(id);
        }
    }

    /// Whether what `load` brings of message `ts` may be older than the loaded copy.
    fn moved_on(&self, load: &Load, channel: &str, ts: &str) -> bool {
        has(&load.changed, channel, ts) || self.pending_edits.on_its_way(channel, ts)
    }

    /// Page `id` landed, `first` in place of the list, with `has_more` after it. What happened
    /// since it was asked for stays.
    pub(crate) fn threads_page(
        &mut self,
        id: u64,
        first: bool,
        mut page: Vec<ThreadEntry>,
        has_more: bool,
    ) {
        let load = self.views.threads.take_load(id);
        for e in &mut page {
            self.catch_up(&load, e);
        }
        let t = &mut self.views.threads;
        let was_bold = t.any_bold();
        if first {
            t.items.clear();
            t.at.clear();
        }
        t.add(page);
        // The whole list: a kept thread that is not on it is gone or unfollowed. A last
        // "Load more" page says less: a gap may have named a thread during that load.
        if first && !has_more {
            t.unlisted.clear();
        }
        t.has_more = has_more;
        t.place_others(was_bold);
        self.views.touch();
    }

    /// Brings `e`, as a page has it, up to date with what happened during `load`.
    fn catch_up(&self, load: &Load, e: &mut ThreadEntry) {
        let channel = e.channel.clone();
        let listed = self.views.threads.entry(&channel, &e.root_ts);
        e.root_gone = has(&load.removed, &channel, &e.root_ts)
            || listed.is_some_and(|l| l.root_gone)
                && e.msgs[0].subtype.as_deref() != Some("tombstone");
        let newer = |ts: &str| {
            let moved = self.moved_on(load, &channel, ts);
            self.find(&channel, ts).filter(|_| moved)
        };
        let shown: Vec<String> = e.msgs.iter().map(|m| m.ts.clone()).collect();
        for ts in &shown {
            if let Some(loaded) = newer(ts) {
                e.msgs.update(ts, |m| *m = loaded.clone());
            }
        }
        let mut arrived: Vec<_> = (load.arrived.iter())
            .filter(|(r, _)| r.channel == channel && root_of(r) == Some(&e.root_ts))
            .collect();
        arrived.sort_by_key(|(r, _)| ts_num(&r.ts));
        let came: Vec<_> = arrived.iter().map(|(r, k)| (r.ts.as_str(), *k)).collect();
        let count = newer(&e.root_ts).map(|r| r.reply_count);
        let was = listed.map(|l| &l.state);
        let gone = |ts: &str| has(&load.removed, &channel, ts);
        e.state.catch_up(was, count, &came, gone);
        for (r, _) in arrived.into_iter().filter(|(r, _)| e.state.shows(&r.ts)) {
            insert_sorted(&mut e.msgs, r.clone());
        }
        e.trim();
        if count.is_none() {
            let latest = e.state.latest().map(str::to_string);
            e.msgs.update(&e.root_ts, |p| {
                p.reply_count = e.state.count();
                if latest.as_deref().map(ts_num) > p.latest_reply.as_deref().map(ts_num) {
                    p.latest_reply = latest.clone();
                }
            });
        }
        for (_, _, read) in (load.read.iter()).filter(|(c, r, _)| *c == channel && *r == e.root_ts)
        {
            let read = read.as_deref().unwrap_or(e.latest()).to_string();
            e.state.read_to(&read);
        }
        e.rank = (e.state.unread() > 0, ts_num(e.latest()));
    }

    /// The thread pane's fetch `id` brought `recs`, thread `root` with its newest replies: its
    /// item shows the same.
    pub(crate) fn listed_fetched(
        &mut self,
        channel: &str,
        root: &str,
        id: u64,
        recs: &[MessageRecord],
    ) {
        // The pane shows these: one kept by name is read with them.
        let newest = recs.iter().map(|r| r.ts.as_str());
        let newest = newest.max_by_key(|ts| ts_num(ts));
        if (self.views.threads.unlisted).read(channel, root, newest) {
            self.views.touch();
        }
        let load = self.views.threads.take_load(id);
        let Some(i) = self.views.threads.slot(channel, root).filter(|_| {
            // A fetch without the root says nothing of the thread.
            load.id == id && recs.iter().any(|r| r.ts == root)
        }) else {
            return;
        };
        let same = |r: &MessageRecord| !self.moved_on(&load, channel, &r.ts);
        let newer: Vec<&MessageRecord> = recs
            .iter()
            .filter(|r| !has(&load.removed, channel, &r.ts) && same(r))
            .collect();
        let threads = &mut self.views.threads;
        let e = &mut threads.items[i];
        // The replies it lacks were deleted while no event could say so.
        let has = |ts: &str| {
            let arrived = load.arrived.iter().map(|(r, _)| r);
            recs.iter().chain(arrived).any(|r| r.ts == ts)
        };
        let latest = ts_num(e.latest());
        let count = newer.iter().find(|r| r.ts == root).map(|r| r.reply_count);
        e.state.fetched(count, has);
        threads.trim(i);
        for r in newer {
            let e = &mut threads.items[i];
            if !e.msgs.update(&r.ts, |m| *m = r.clone()) && ts_num(&r.ts) > latest {
                e.state.arrive(&r.ts, Kind::Seen);
                threads.show(i, r.clone());
            }
        }
        self.views.touch();
    }

    pub(super) fn threads_key(&self) -> ThreadsKey {
        let sends = self.local.iter().filter(|l| l.rec.thread_ts.is_some());
        let mut boxes = HashMap::new();
        for e in &self.views.threads.items {
            if !boxes.contains_key(&e.channel) {
                boxes.insert(e.channel.clone(), self.reply_box(&e.channel));
            }
        }
        ThreadsKey {
            pins: self.pins.generation,
            sends: sends.map(|l| (l.id, l.failed, l.echo.is_some())).collect(),
            boxes,
        }
    }

    fn reply_box(&self, channel: &str) -> ReplyBox {
        let bar = self.composer_bar(channel);
        let known = self.convs.iter().any(|c| c.id == channel);
        ReplyBox {
            can_reply: known && bar.is_none() && !self.refuses_sends(channel),
            bar,
        }
    }

    pub(super) fn thread_rows(&mut self, tz: chrono_tz::Tz) -> ThreadList {
        let boxes = self.threads_key().boxes;
        let key = self.row_parts(tz);
        let names = Names::new(
            &self.users,
            &self.convs,
            &self.groups,
            &self.emoji,
            self.self_id.as_deref(),
            self.display,
        )
        .with_pins(&self.pins);
        let me = self.self_id.as_deref();
        let ctx = RowContext {
            self_id: me,
            read_cursor: None,
            saved: Some(self.views.saved.open()),
            uses: None,
            texts: None,
            hidden_files: Some(&self.hidden_files),
        };
        let t = &mut self.views.threads;
        let items = (t.items.iter_mut().filter(|e| !e.root_gone))
            .filter_map(|e| {
                let local = local_rows(&self.local, &e.channel, Some(&e.root_ts));
                let rows = e.msgs.rows(&local, &names, key.clone(), ctx);
                if rows.is_empty() {
                    return None;
                }
                let conv = self.convs.iter().find(|c| c.id == e.channel);
                let row = conv.map(|c| channel_row(c, &names));
                let reply = boxes.get(&e.channel).cloned().unwrap_or_default();
                let (label, target) = row.as_ref().map(broadcast_label).unwrap_or_default();
                Some(ThreadItem {
                    channel: e.channel.clone(),
                    thread_ts: e.root_ts.clone(),
                    title: row.as_ref().map(title).unwrap_or_default(),
                    kind: row.as_ref().map_or(ChannelKind::Channel, |r| r.kind),
                    avatar: row.and_then(|r| r.avatar),
                    rows: rows.into_iter().collect(),
                    hidden: e.state.hidden(),
                    unread: e.state.unread(),
                    can_reply: reply.can_reply,
                    composer_bar: reply.bar,
                    broadcast_label: label,
                    broadcast_target: target,
                    last_own_ts: last_own(&e.msgs, me),
                })
            })
            .collect();
        ThreadList {
            items,
            has_more: t.has_more,
            loading_more: t.loading_more,
        }
    }
}
