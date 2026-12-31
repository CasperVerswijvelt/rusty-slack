//! `Model` methods: messages.

use super::*;
use crate::replies::MAX_REPLIERS;

/// A message [`Model::remove`] took, to put back with [`Model::restore`].
pub(crate) struct Removed {
    pub rec: MessageRecord,
    /// The windows that had it, by [`OpenConv::opening`], and whether in the thread.
    from: Vec<(u64, bool)>,
}

impl Model {
    /// Adds a pending message; returns its local id. `rich` for a document send.
    #[allow(clippy::too_many_arguments)]
    pub fn add_local(
        &mut self,
        channel: String,
        thread_ts: Option<String>,
        text: String,
        broadcast: bool,
        ts: String,
        draft: Option<u64>,
        rich: Option<RichSend>,
    ) -> u64 {
        self.next_local += 1;
        let id = self.next_local;
        self.local.push(Local {
            id,
            rec: MessageRecord {
                root: None,
                channel,
                ts,
                user: self.self_id.clone(),
                text,
                edited: false,
                reply_count: 0,
                subtype: None,
                author_name: None,
                bot_id: None,
                app_id: None,
                bot: None,
                thread_ts,
                latest_reply: None,
                reply_users: Vec::new(),
                reactions: Vec::new(),
                files: Vec::new(),
                files_deleted: false,
                attachments: rich
                    .iter()
                    .flat_map(|r| &r.gifs)
                    .map(crate::gifs::attachment)
                    .collect(),
                blocks: Vec::new(),
                pinned_to: Vec::new(),
                rich_text: rich
                    .as_ref()
                    .map(|r| crate::compose::rich_values(&r.blocks))
                    .unwrap_or_default(),
            },
            broadcast,
            failed: false,
            lost: false,
            draft,
            stored: None,
            unkept: None,
            out: None,
            echo: None,
            echo_by_text: false,
            unnamed: false,
            rich,
        });
        id
    }

    /// Local message `id` did not go out and will not: its row goes, and its composer gets
    /// back the text, after what it holds, and the GIFs.
    pub fn hand_back(&mut self, id: u64) {
        let Some(at) = self.local.iter().position(|l| l.id == id) else {
            return;
        };
        let l = self.take_local(at);
        let key = composer_key(&l.rec.channel, l.rec.thread_ts.as_deref());
        for tile in crate::gifs::tiles(l.rich.map_or_else(Vec::new, |r| r.gifs)) {
            self.uploads.add_gif(&key, tile);
        }
        // A send of GIFs alone has no text.
        if let Some(out) = l.out.filter(|_| !l.rec.text.is_empty()) {
            self.uploads.restore(&key, out);
        }
    }

    /// Local message `id` is on Slack.
    pub fn drop_local(&mut self, id: u64) {
        if let Some(at) = self.local.iter().position(|l| l.id == id) {
            self.take_local(at);
        }
    }

    pub fn local_mut(&mut self, id: u64) -> Option<&mut Local> {
        self.local.iter_mut().find(|l| l.id == id)
    }

    /// Replaces local message `id` with `rec`, the message Slack posted. Shown once even when
    /// it is already there (D33). Another row that took its echo shows again. Returns the
    /// thread parent whose reply count went up.
    pub fn posted(&mut self, id: u64, rec: MessageRecord) -> Option<MessageRecord> {
        self.drop_local(id);
        self.confirmed(rec)
    }

    /// Message `ts` is one of our sends: no other row is it.
    pub fn note_post(&mut self, channel: &str, ts: &str) {
        if self.recent_posts.len() == RECENT_POSTS {
            self.recent_posts.pop_front();
        }
        self.recent_posts.push_back((channel.into(), ts.into()));
    }

    pub fn is_recent_post(&self, channel: &str, ts: &str) -> bool {
        let mut posts = self.recent_posts.iter();
        posts.any(|(c, t)| c == channel && t == ts)
    }

    /// Shows `rec`, a message Slack confirmed posting without a local row (a send with
    /// files), as [`Model::posted`] does.
    pub fn confirmed(&mut self, rec: MessageRecord) -> Option<MessageRecord> {
        for l in &mut self.local {
            if l.rec.channel == rec.channel && l.echo.as_deref() == Some(rec.ts.as_str()) {
                l.echo = None;
                l.echo_by_text = false;
            }
        }
        self.note_post(&rec.channel, &rec.ts);
        self.arrived(&rec);
        self.views.sent.posted(&rec);
        self.views.touch();
        let channel = rec.channel.clone();
        self.add_new(&rec);
        let root = rec.thread_ts.clone().filter(|t| *t != rec.ts)?;
        self.follows.set(&channel, &root, true);
        self.reply_added(&channel, &root, &rec.ts, rec.user.as_deref())
    }

    /// Puts `rec`, a message just posted, in every window that shows its place, once.
    pub fn add_new(&mut self, rec: &MessageRecord) {
        let root = rec.thread_ts.as_deref().filter(|t| *t != rec.ts);
        let in_channel = root.is_none() || rec.subtype.as_deref() == Some("thread_broadcast");
        let me = self.self_id.clone();
        for c in self.conversations_mut() {
            if in_channel && c.shows_latest(&rec.channel) {
                insert_sorted(&mut c.messages, rec.clone());
            } else if in_channel && c.shows(&rec.channel) {
                c.note_arrival(rec, me.as_deref());
            }
            if let Some(root) = root
                && let Some(t) = c.thread.as_mut().filter(|t| t.is(&rec.channel, root))
            {
                insert_sorted(&mut t.messages, rec.clone());
            }
        }
    }

    /// Counts reply `ts` on the loaded copies of parent `root`, once: only a reply newer than
    /// the parent's latest raises its count. Its `author` joins the repliers once, while there
    /// is room. Returns the updated parent, as the cache may keep it.
    pub fn reply_added(
        &mut self,
        channel: &str,
        root: &str,
        ts: &str,
        author: Option<&str>,
    ) -> Option<MessageRecord> {
        let mut parent = None;
        self.update(channel, root, |p| {
            let latest = p.latest_reply.as_deref();
            let newer = latest.is_none_or(|l| ts_num(l) < ts_num(ts));
            let joins = author.filter(|a| {
                p.reply_users.len() < MAX_REPLIERS && !p.reply_users.iter().any(|u| u == a)
            });
            if !newer && joins.is_none() {
                return;
            }
            if let Some(a) = joins {
                p.reply_users.push(a.to_string());
            }
            if newer {
                p.reply_count += 1;
                p.thread_ts = Some(root.to_string());
                p.latest_reply = Some(ts.to_string());
            }
            parent = Some(p.clone());
        });
        // The cache may lack what lies around one only the Threads view holds.
        let parent = parent.filter(|_| !self.only_listed(channel, root));
        parent.map(|p| self.cached(p))
    }

    /// Hides the pending message the own message `rec` echoes (D33): in its conversation and
    /// thread, the one sent with the echo's `client_msg_id`; else the oldest unsent one with
    /// the same text (links compared by what they show, as Slack auto-links), else the oldest
    /// unsent one without an echo. An id or text match also takes a row hidden by a fallback
    /// echo; that earlier message then shows as sent. Else a failed row with the same id or
    /// text is dropped: Slack took it, the answer was lost. A row sent with another id than
    /// the echo's is never taken. The echo of a message already posted changes nothing.
    pub fn echoed(&mut self, rec: &MessageRecord, client_msg_id: Option<&str>) {
        if self.is_recent_post(&rec.channel, &rec.ts) {
            return;
        }
        let thread = rec.thread_ts.as_deref().filter(|t| *t != rec.ts);
        let here = |l: &Local| l.rec.channel == rec.channel && l.rec.thread_ts.as_deref() == thread;
        fn id_of(l: &Local) -> Option<&str> {
            l.rich.as_ref().map(|r| r.client_msg_id.as_str())
        }
        if let Some(id) = client_msg_id
            && let Some(i) = self
                .local
                .iter()
                .position(|l| here(l) && id_of(l) == Some(id))
        {
            if self.local[i].failed {
                self.take_local(i);
            } else {
                self.outbox_gone.extend(self.local[i].stored.take());
                self.local[i].echo = Some(rec.ts.clone());
                self.local[i].echo_by_text = true;
            }
            return;
        }
        // Both carry an id and they differ: another send.
        let here = |l: &Local| here(l) && !(client_msg_id.is_some() && id_of(l).is_some());
        let unsent = |l: &Local| !l.failed && here(l);
        // A blank text (a GIF alone, files without a comment) tells no messages apart.
        let shown = unlinked(&rec.text);
        let same_text = |l: &Local| !shown.is_empty() && unlinked(&l.rec.text) == shown;
        let by_text = self
            .local
            .iter()
            .position(|l| unsent(l) && !l.echo_by_text && same_text(l));
        let failed = self
            .local
            .iter()
            .position(|l| l.failed && here(l) && same_text(l));
        if let (None, Some(i)) = (by_text, failed) {
            self.take_local(i);
            return;
        }
        let at = by_text.or_else(|| {
            self.local
                .iter()
                .position(|l| unsent(l) && l.echo.is_none())
        });
        if let Some(i) = at {
            self.local[i].echo = Some(rec.ts.clone());
            self.local[i].echo_by_text = by_text.is_some();
        }
    }

    /// The loaded lists of `channel` and its threads, in every window.
    fn rows_mut(&mut self, channel: &str) -> impl Iterator<Item = &mut Messages> {
        self.conversations_mut()
            .flat_map(move |c| c.rows_of_mut(channel))
    }

    /// Runs `f` on every loaded copy of message `ts` (channel rows and threads in every window,
    /// and the Threads view).
    /// Returns whether one was found.
    pub fn update(
        &mut self,
        channel: &str,
        ts: &str,
        mut f: impl FnMut(&mut MessageRecord),
    ) -> bool {
        // Copies kept for refetches first, so a value `f` captures ends with a loaded copy.
        for r in self
            .fetches
            .iter_mut()
            .flat_map(|f| &mut f.arrived)
            .filter(|r| r.channel == channel && r.ts == ts)
        {
            f(r);
        }
        let mut found = self.views.update_listed(channel, ts, &mut f);
        for rows in self.rows_mut(channel) {
            found |= rows.update(ts, &mut f);
        }
        if found {
            self.views.note_changed(channel, ts);
        }
        found
    }

    /// Builds the loaded rows of message `ts` again.
    pub fn redraw(&mut self, channel: &str, ts: &str) {
        self.views.redraw_listed(channel, ts);
        self.rows_mut(channel).for_each(|rows| rows.redraw(ts));
    }

    /// Takes over what a refetch changed in the messages whose controls were used.
    pub(super) fn settle_uses(&mut self) {
        let mut uses = std::mem::take(&mut self.uses);
        let changed = uses.settle(|channel, ts| self.copies(channel, ts).collect());
        self.uses = uses;
        for (channel, ts) in changed {
            self.redraw(&channel, &ts);
        }
    }

    /// Puts your changes on their way on the rows that came without them, from the cache or
    /// from Slack.
    pub(super) fn show_wishes(&mut self) {
        let turns = std::mem::take(&mut self.turns);
        let me = self.self_id.clone().unwrap_or_default();
        for (channel, ts) in turns.messages() {
            let emoji = self.emoji.clone();
            let put = |r: &mut MessageRecord| turns.put(r, false, &me, &emoji);
            let without = |r: &MessageRecord| {
                let mut wished = r.clone();
                put(&mut wished);
                wished != *r
            };
            if self.copies(&channel, &ts).any(without) {
                self.update(&channel, &ts, put);
            }
        }
        self.turns = turns;
    }

    /// A loaded copy of message `ts`.
    pub fn find(&self, channel: &str, ts: &str) -> Option<&MessageRecord> {
        self.copies(channel, ts).next()
    }

    /// The loaded copies of message `ts`: those of [`Model::open_copies`], then the listed one.
    pub fn copies(&self, channel: &str, ts: &str) -> impl Iterator<Item = &MessageRecord> {
        let listed = self.views.threads.copy(channel, ts);
        self.open_copies(channel, ts).chain(listed)
    }

    /// [`Model::copies`] in the open conversations: the channel's, then the open thread's, then
    /// those in the other windows.
    pub fn open_copies(&self, channel: &str, ts: &str) -> impl Iterator<Item = &MessageRecord> {
        self.conversations()
            .flat_map(move |c| c.rows_of(channel))
            .filter_map(move |rows| rows.iter().find(|m| m.ts == ts))
    }

    /// [`Model::find`], as the cache may keep it.
    pub fn find_cached(&self, channel: &str, ts: &str) -> Option<MessageRecord> {
        let row = self.find(channel, ts).cloned();
        row.map(|r| self.cached(r))
    }

    /// `row` as the cache may keep it: as Slack last confirmed it. Every cache write of a
    /// loaded row goes through this.
    pub fn cached(&self, row: MessageRecord) -> MessageRecord {
        let mut row = self.pending_edits.cached(row);
        let me = self.self_id.as_deref().unwrap_or_default();
        self.turns.put(&mut row, true, me, &self.emoji);
        row
    }

    /// [`Model::cached`] for each of `rows`.
    pub fn cached_all(&self, rows: Vec<MessageRecord>) -> Vec<MessageRecord> {
        rows.into_iter().map(|r| self.cached(r)).collect()
    }

    /// Removes every loaded copy of message `ts`; returns what [`Model::restore`] puts back.
    pub fn remove(&mut self, channel: &str, ts: &str) -> Option<Removed> {
        self.uses.remove(channel, ts);
        self.forget_arrival(channel, ts);
        for f in &mut self.fetches {
            f.arrived.retain(|r| r.channel != channel || r.ts != ts);
        }
        let mut found = self.views.remove_listed(channel, ts);
        let mut from = Vec::new();
        let mut take = |rows: &mut Messages, place| {
            if let Some(at) = rows.iter().position(|m| m.ts == ts) {
                found = Some(rows.remove(at));
                from.push(place);
            }
        };
        for c in self.conversations_mut() {
            if c.selected.as_deref() == Some(channel) {
                take(&mut c.messages, (c.opening, false));
            }
            if let Some(t) = c.thread.as_mut().filter(|t| t.channel == channel) {
                take(&mut t.messages, (c.opening, true));
            }
        }
        // The replies sent to the channel no longer quote a parent that is gone. A delete
        // that fails puts it back, and they quote it again (`thread_line::fill`).
        let quoting: Vec<String> = (self.conversations().flat_map(|c| c.messages.iter()))
            .filter(|r| r.channel == channel && r.broadcast_of() == Some(ts))
            .map(|r| r.ts.clone())
            .collect();
        for reply in quoting {
            self.update(channel, &reply, |r| r.root = Some(RootRecord::default()));
        }
        if found.is_some() {
            std::sync::Arc::make_mut(&mut self.deleted_messages).insert(ts.into());
        }
        found.map(|rec| Removed { rec, from })
    }

    /// Puts back a message [`Model::remove`] took, in the windows and the Threads item that had
    /// it and where it still fits.
    pub fn restore(&mut self, Removed { rec, from }: Removed) {
        std::sync::Arc::make_mut(&mut self.deleted_messages).remove(&rec.ts);
        self.views.restore_listed(&rec);
        let channel = rec.channel.as_str();
        for c in self.conversations_mut() {
            if from.contains(&(c.opening, false)) && c.selected.as_deref() == Some(channel) {
                insert_sorted(&mut c.messages, rec.clone());
            }
            if from.contains(&(c.opening, true))
                && let Some(t) = c.thread.as_mut().filter(|t| t.channel == channel)
                && (t.root_ts == rec.ts || rec.thread_ts.as_deref() == Some(t.root_ts.as_str()))
            {
                insert_sorted(&mut t.messages, rec.clone());
            }
        }
    }
}
