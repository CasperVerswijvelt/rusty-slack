//! The threads of the Threads view: what the list holds and how a change of a message reaches it.
//! A listed row is one more loaded copy of its message; [`crate::model::Model`] asks here for a
//! thread that is not on the list too, which is one map lookup.

use super::{ThreadItem, ThreadList, ViewKind, ViewStatus, Views};
use crate::ComposerBar;
use crate::model::{Model, Names, insert_sorted, last_own, local_rows};
use crate::rows::Messages;
use crate::view::{ChannelKind, RowContext, broadcast_label, title, ts_num};
use crate::view_sidebar::channel_row;
use slack_store::MessageRecord;
use std::collections::HashMap;

/// Replies an item shows when its page lands.
const THREAD_REPLIES: usize = 2;
/// Most replies an item shows as new ones arrive: then its oldest counts as hidden.
const MOST_REPLIES: usize = 20;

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
    /// Whether an item is unread, as the Threads row last heard it.
    pub any_unread: bool,
    /// Slack's counts said that a thread is unread while no item was.
    pub others_unread: bool,
}

pub(crate) struct ThreadEntry {
    pub channel: String,
    pub root_ts: String,
    /// The ts it is read up to. The shown replies after it are unread, but for `quiet`.
    read: String,
    /// Replies that are never unread: yours, and those seen as they came.
    quiet: Vec<String>,
    /// Unread replies the item does not show.
    unread_hidden: u32,
    /// The root, then its newest replies, oldest first.
    pub msgs: Messages,
    /// Set as the page lands: nothing that happens later moves an item on screen.
    rank: Rank,
    /// The replies removed since the page landed.
    gone: Vec<Gone>,
    /// The root was deleted: the item is left out until it comes back, or its tombstone does.
    root_gone: bool,
}

#[derive(Clone)]
struct Gone {
    rec: MessageRecord,
    /// The root's count still has it.
    counted: bool,
    /// Slack said that it is deleted: else your delete is on its way.
    confirmed: bool,
}

/// What [`Views::read_thread`] changed: where the thread was read up to, and how many hidden
/// replies were unread.
pub(crate) type WasRead = (String, u32);

/// What happened while an answer was on its way: it may be older than this.
#[derive(Default)]
struct Load {
    id: u64,
    /// (channel, ts).
    changed: Vec<(String, String)>,
    removed: Vec<(String, String)>,
    /// With whether it was seen as it came.
    arrived: Vec<(MessageRecord, bool)>,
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

/// A thread entry from the root and its newest replies (any order), `unread` of them unread.
pub(crate) fn thread_entry(
    channel: String,
    root: MessageRecord,
    mut replies: Vec<MessageRecord>,
    unread: u32,
    me: Option<&str>,
) -> ThreadEntry {
    replies.sort_by_key(|m| ts_num(&m.ts));
    let skip = replies.len().saturating_sub(THREAD_REPLIES);
    let root_ts = root.ts.clone();
    let msgs: Vec<MessageRecord> = std::iter::once(root)
        .chain(replies.into_iter().skip(skip))
        .collect();
    let (own, others): (Vec<_>, Vec<_>) = (msgs[1..].iter().rev())
        .map(|m| (m.ts.clone(), me.is_some() && m.user.as_deref() == me))
        .partition(|(_, own)| *own);
    let mut e = ThreadEntry {
        channel,
        read: root_ts.clone(),
        root_ts,
        quiet: own.into_iter().map(|(ts, _)| ts).collect(),
        unread_hidden: unread.saturating_sub(others.len() as u32),
        msgs: msgs.into(),
        rank: Rank::default(),
        gone: Vec::new(),
        root_gone: false,
    };
    if unread == 0 {
        e.read = e.latest().to_string();
    } else if let Some((ts, _)) = others.get(unread as usize) {
        e.read = ts.clone();
    }
    e
}

impl ThreadEntry {
    fn replies(&self) -> &[MessageRecord] {
        self.msgs.get(1..).unwrap_or_default()
    }

    /// Replies the root counts and the item does not show.
    fn hidden(&self) -> u32 {
        let count = self.msgs.first().map_or(0, |r| r.reply_count);
        let gone = self.gone.iter().filter(|g| g.counted).count();
        count.saturating_sub((self.replies().len() + gone) as u32)
    }

    /// The newest reply's ts, as far as known.
    fn latest(&self) -> &str {
        let root = self.msgs.first().and_then(|r| r.latest_reply.as_deref());
        let left = root.filter(|ts| self.gone.iter().all(|g| g.rec.ts != *ts));
        let shown = self.replies().last().map(|m| m.ts.as_str());
        shown.or(left).unwrap_or(&self.root_ts)
    }

    fn is_unread(&self, m: &MessageRecord) -> bool {
        ts_num(&m.ts) > ts_num(&self.read) && !self.quiet.contains(&m.ts)
    }

    fn unread(&self) -> u32 {
        let shown = self.replies().iter().filter(|m| self.is_unread(m));
        self.unread_hidden + shown.count() as u32
    }

    /// Whether reply `rec` goes among the shown ones: not when it is there, was removed, or is
    /// an older one the item hides.
    fn takes(&self, rec: &MessageRecord) -> bool {
        let key = ts_num(&rec.ts);
        let known = self.replies().iter().any(|m| m.ts == rec.ts)
            || self.gone.iter().any(|g| g.rec.ts == rec.ts);
        let after = (self.replies().first()).map_or(self.latest(), |f| f.ts.as_str());
        !known && (self.hidden() == 0 || key > ts_num(after))
    }

    /// Shows reply `rec`; returns the ts of those that no longer fit.
    fn show(&mut self, rec: MessageRecord) -> Vec<String> {
        insert_sorted(&mut self.msgs, rec);
        let over = self.replies().len().saturating_sub(MOST_REPLIES);
        let out = self.msgs.splice(1..1 + over, Vec::new());
        self.unread_hidden += out.iter().filter(|m| self.is_unread(m)).count() as u32;
        out.into_iter().map(|m| m.ts).collect()
    }

    /// Read up to `last_read`, all of it without one.
    fn mark(&mut self, last_read: Option<&str>) {
        let read = last_read.unwrap_or(self.latest()).to_string();
        let first = self.replies().first();
        // The hidden ones are older than those shown.
        if first.is_none_or(|f| ts_num(&read) >= ts_num(&f.ts)) {
            self.unread_hidden = 0;
        }
        self.read = read;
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

    /// Shows reply `rec` in item `i`.
    fn show(&mut self, i: usize, rec: MessageRecord) {
        let at = self.at.entry(rec.channel.clone()).or_default();
        at.insert(rec.ts.clone(), i);
        for ts in self.items[i].show(rec) {
            at.remove(&ts);
        }
    }

    /// Takes reply `ts` out of item `i`.
    fn take(&mut self, i: usize, ts: &str) -> Option<MessageRecord> {
        let e = &mut self.items[i];
        let pos = e.msgs.iter().position(|m| m.ts == ts)?;
        if let Some(at) = self.at.get_mut(&e.channel) {
            at.remove(ts);
        }
        Some(e.msgs.remove(pos))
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
        let count = |e: &ThreadEntry| e.msgs.first().map_or(0, |r| r.reply_count);
        let before = count(e);
        e.msgs.update(ts, f);
        // Slack counted that many removed replies out: those it confirmed first.
        for _ in 0..before.saturating_sub(count(e)) {
            let gone = e.gone.iter_mut().filter(|g| g.counted);
            if let Some(g) = gone.min_by_key(|g| !g.confirmed) {
                g.counted = false;
            }
        }
        if e.msgs[0].subtype.as_deref() == Some("tombstone") {
            e.root_gone = false;
        }
        !(e.root_gone && e.root_ts == ts)
    }

    fn remove(&mut self, channel: &str, ts: &str) -> Option<MessageRecord> {
        for l in &mut self.loads {
            l.arrived
                .retain(|(r, _)| r.channel != channel || r.ts != ts);
            l.removed.push((channel.into(), ts.into()));
        }
        let i = self.slot(channel, ts)?;
        let e = &mut self.items[i];
        if e.root_ts == ts {
            let was_gone = std::mem::replace(&mut e.root_gone, true);
            return e.msgs.first().filter(|_| !was_gone).cloned();
        }
        let rec = self.take(i, ts)?;
        self.items[i].gone.push(Gone {
            rec: rec.clone(),
            counted: true,
            confirmed: false,
        });
        Some(rec)
    }

    /// Slack said that message `ts`, removed before, is deleted.
    pub fn confirm_removed(&mut self, channel: &str, ts: &str) {
        let items = self.items.iter_mut().filter(|e| e.channel == channel);
        for g in items.flat_map(|e| &mut e.gone).filter(|g| g.rec.ts == ts) {
            g.confirmed = true;
        }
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
            e.msgs.update(root, |m| *m = rec.clone());
        } else if let Some(at) = e.gone.iter().position(|g| g.rec.ts == rec.ts) {
            e.gone.remove(at);
            self.show(i, rec.clone());
        }
    }

    /// A reply came in, or yours was posted. `seen`: it does not count as unread. Returns
    /// whether its thread is listed and shows it now.
    fn arrived(&mut self, rec: &MessageRecord, seen: bool) -> bool {
        let Some(root) = root_of(rec) else {
            return false;
        };
        for l in &mut self.loads {
            l.arrived
                .retain(|(r, _)| r.channel != rec.channel || r.ts != rec.ts);
            l.arrived.push((rec.clone(), seen));
        }
        let Some(i) = self.slot(&rec.channel, root) else {
            return false;
        };
        let e = &mut self.items[i];
        if !e.takes(rec) {
            return false;
        }
        if seen {
            e.quiet.push(rec.ts.clone());
        }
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
}

impl Views {
    /// The Threads row is bold while a listed thread is unread, or Slack counted another one.
    fn threads_changed(&mut self) {
        let any = self.threads.items.iter().any(|e| e.unread() > 0);
        if any != self.threads.any_unread {
            self.threads.any_unread = any;
            self.thread_counts.has_unreads = any || self.threads.others_unread;
        }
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
        self.threads.note_read(channel, thread_ts, last_read);
        let Some(e) = self.threads.entry_mut(channel, thread_ts) else {
            return false;
        };
        let before = e.unread();
        e.mark(last_read);
        let changed = e.unread() != before;
        if changed {
            self.threads_changed();
        }
        changed
    }

    /// You read listed thread `root` up to `upto`, or to its end. Returns the ts to mark it at
    /// and what a refusal puts back; `None` when it is not listed as unread.
    pub fn read_thread(
        &mut self,
        channel: &str,
        root: &str,
        upto: Option<&str>,
    ) -> Option<(String, WasRead)> {
        let e = self.threads.entry_mut(channel, root)?;
        if e.unread() == 0 {
            return None;
        }
        let upto = upto.unwrap_or(e.latest()).to_string();
        let (read, hidden) = (e.read.clone(), e.unread_hidden);
        e.mark(Some(&upto));
        let before = (read, hidden - e.unread_hidden);
        self.threads.note_read(channel, root, Some(&upto));
        self.threads_changed();
        Some((upto, before))
    }

    /// Slack did not take the mark of [`Views::read_thread`] at `upto`.
    pub fn thread_not_read(&mut self, channel: &str, root: &str, upto: &str, before: WasRead) {
        for l in &mut self.threads.loads {
            l.read.retain(|(c, r, _)| c != channel || r != root);
        }
        if let Some(e) = self.threads.entry_mut(channel, root)
            && e.read == upto
        {
            e.read = before.0;
            e.unread_hidden += before.1;
            self.threads_changed();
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
        let rec = self.threads.remove(channel, ts)?;
        self.threads_changed();
        Some(rec)
    }

    pub fn restore_listed(&mut self, rec: &MessageRecord) {
        self.threads.restore(rec);
        self.threads_changed();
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
        let seen = mine || open();
        if self.views.threads.arrived(rec, seen) {
            self.views.threads_changed();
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
        if first {
            t.items.clear();
            t.at.clear();
        }
        t.add(page);
        t.has_more = has_more;
        // Slack's counts meant a thread this page brought, or one read since.
        let any = t.items.iter().any(|e| e.unread() > 0);
        t.others_unread &= has_more && (t.any_unread || !any);
        t.any_unread = any;
        self.views.thread_counts.has_unreads = any || t.others_unread;
        self.views.touch();
    }

    /// Brings `e`, as a page has it, up to date with what happened during `load`.
    fn catch_up(&self, load: &Load, e: &mut ThreadEntry) {
        let channel = e.channel.clone();
        let latest = ts_num(e.latest());
        let listed = self.views.threads.entry(&channel, &e.root_ts);
        let was_gone = listed.map_or(&[][..], |l| &l.gone);
        e.root_gone = has(&load.removed, &channel, &e.root_ts)
            || listed.is_some_and(|l| l.root_gone)
                && e.msgs[0].subtype.as_deref() != Some("tombstone");
        let shown: Vec<String> = e.msgs.iter().map(|m| m.ts.clone()).collect();
        for ts in &shown {
            let gone = was_gone.iter().find(|g| g.rec.ts == *ts);
            if *ts != e.root_ts && (gone.is_some() || has(&load.removed, &channel, ts)) {
                let at = e.msgs.iter().position(|m| m.ts == *ts).unwrap_or_default();
                e.gone.push(Gone {
                    rec: e.msgs.remove(at),
                    counted: true,
                    confirmed: gone.is_some_and(|g| g.confirmed),
                });
            } else if self.moved_on(load, &channel, ts)
                && let Some(loaded) = self.find(&channel, ts).cloned()
            {
                e.msgs.update(ts, |m| *m = loaded.clone());
                if *ts == e.root_ts {
                    // The loaded root still counts what it did.
                    let kept = was_gone.iter().filter(|g| !shown.contains(&g.rec.ts));
                    e.gone.extend(kept.cloned());
                }
            }
        }
        let root = e.root_ts.clone();
        let mut arrived: Vec<_> = (load.arrived.iter())
            .filter(|(r, _)| r.channel == channel && root_of(r) == Some(&root))
            .collect();
        arrived.sort_by_key(|(r, _)| ts_num(&r.ts));
        for (r, seen) in arrived {
            if *seen {
                e.quiet.push(r.ts.clone());
            }
            if ts_num(&r.ts) <= latest {
                continue;
            }
            e.show(r.clone());
            e.msgs.update(&root, |p| {
                let counted = p.latest_reply.as_deref().map(ts_num) >= Some(ts_num(&r.ts));
                if !counted {
                    p.reply_count += 1;
                    p.latest_reply = Some(r.ts.clone());
                }
            });
        }
        for (_, _, last_read) in (load.read.iter()).filter(|(c, r, _)| *c == channel && *r == root)
        {
            e.mark(last_read.as_deref());
        }
        e.rank = (e.unread() > 0, ts_num(e.latest()));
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
        for r in newer {
            if threads.items[i].msgs.update(&r.ts, |m| *m = r.clone()) {
                if r.ts == root {
                    threads.items[i].gone.retain_mut(|g| {
                        g.counted = recs.iter().any(|r| r.ts == g.rec.ts);
                        g.counted
                    });
                }
            } else if ts_num(&r.ts) > ts_num(threads.items[i].latest()) {
                threads.items[i].quiet.push(r.ts.clone());
                threads.show(i, r.clone());
            }
        }
        // Deleted while no event could say so.
        let kept = |m: &MessageRecord| {
            let here = |r: &MessageRecord| r.ts == m.ts;
            recs.iter().any(here) || load.arrived.iter().any(|(r, _)| here(r))
        };
        let out: Vec<String> = (threads.items[i].replies().iter())
            .filter(|m| !kept(m))
            .map(|m| m.ts.clone())
            .collect();
        for ts in out {
            threads.take(i, &ts);
        }
        self.views.threads_changed();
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
                    hidden: e.hidden(),
                    unread: e.unread(),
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
