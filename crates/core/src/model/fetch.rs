//! `Model` methods: fetch.

use super::*;

impl Model {
    /// Starts a refetch of `channel`'s latest page (`thread`: `None`) or of a thread; returns
    /// its id for [`Model::arrivals`] and [`Model::end_fetch`].
    pub fn begin_fetch(&mut self, channel: &str, thread: Option<&str>) -> u64 {
        self.next_fetch += 1;
        self.fetches.push(Fetch {
            id: self.next_fetch,
            channel: channel.to_string(),
            thread: thread.map(str::to_string),
            arrived: Vec::new(),
            late: false,
        });
        let id = self.next_fetch;
        if let Some(root) = thread {
            self.listed_fetch(channel, root, id);
        }
        id
    }

    /// A message that arrived live (an event or your own post): refetches in flight keep it,
    /// and a listed thread shows it.
    pub fn arrived(&mut self, rec: &MessageRecord) {
        self.listed_arrived(rec);
        for f in self.fetches.iter_mut().filter(|f| f.covers(rec)) {
            f.arrived.retain(|r| r.ts != rec.ts);
            f.arrived.push(rec.clone());
        }
    }

    /// The messages that arrived since refetch `id` began, not in `page`.
    pub fn arrivals(&self, id: u64, page: &[MessageRecord]) -> Vec<MessageRecord> {
        self.fetches
            .iter()
            .filter(|f| f.id == id)
            .flat_map(|f| &f.arrived)
            .filter(|r| page.iter().all(|p| p.ts != r.ts))
            .cloned()
            .collect()
    }

    /// No later fetch of the same has landed: the answer to `id` may.
    pub fn may_land(&self, id: u64) -> bool {
        self.fetches.iter().any(|f| f.id == id && !f.late)
    }

    /// The answer to `id` is in: earlier fetches of the same come too late.
    pub fn landed(&mut self, id: u64) {
        let Some(at) = self.fetches.iter().position(|f| f.id == id) else {
            return;
        };
        let (before, from) = self.fetches.split_at_mut(at);
        let same = |f: &&mut Fetch| f.channel == from[0].channel && f.thread == from[0].thread;
        before.iter_mut().filter(same).for_each(|f| f.late = true);
    }

    /// A latest page of `channel`, asked since the window opened it, is still on its way.
    pub fn fetching(&self, channel: &str) -> bool {
        let since = self.open.opened_fetch;
        let of = |f: &Fetch| f.id > since && f.channel == channel && f.thread.is_none();
        self.fetches.iter().any(of)
    }

    pub fn end_fetch(&mut self, id: u64) {
        self.fetches.retain(|f| f.id != id);
        self.views.threads.end(id);
    }

    /// The open list of `channel` left its newest message: not at the latest until the next
    /// `ViewedLatest`, and a mark waiting out the viewing delay is dropped (D9).
    pub fn scrolled_away(&mut self, channel: &str) {
        if self.open.viewed.as_ref().is_some_and(|v| v.0 == channel) {
            self.open.viewed = None;
        }
        if self
            .open
            .pending_mark
            .as_ref()
            .is_some_and(|p| p.0 == channel)
        {
            self.open.pending_mark = None;
        }
    }

    /// The window in front shows `channel`, and the app last reported its newest message in
    /// view (D9).
    pub fn at_latest(&self, channel: &str) -> bool {
        // Marked unread, or viewing marks nothing: what arrives stays unread too.
        self.auto_mark_allowed(channel)
            && self.front_conv().is_some_and(|conv| {
                let viewed = conv.viewed.as_ref().filter(|(c, _)| c == channel);
                let newest = conv.messages.last();
                self.shown_in(conv) == Some(channel)
                    && viewed.is_some_and(|(_, ts)| newest.is_some_and(|m| m.ts == *ts))
            })
    }

    pub fn has_older(&self) -> bool {
        self.open.has_older()
    }

    /// Opens `id` on `msgs` (its latest cached page) and fixes the divider at its read cursor.
    /// Ends a jump; a conversation the sidebar lacks stays shown while it is the one opened.
    pub fn open(&mut self, id: String, msgs: Vec<MessageRecord>, cached_older: bool) {
        let extra = self.open.is_extra();
        let entering = self.entering.take_if(|v| !extra && v.id == id);
        self.open.window = Window {
            // Another window may know a conversation the sidebar lacks.
            visiting: entering.or_else(|| self.visited(&id).cloned()),
            ..Window::default()
        };
        // Opened again: a mark unread no longer holds off the auto read.
        if self.open.selected.as_deref() != Some(id.as_str()) {
            self.reads.held.remove(&id);
        }
        self.open.open_mark = None;
        self.open.bar_done = false;
        self.open.divider_cursor = self
            .convs
            .iter()
            .find(|c| c.id == id)
            .and_then(|c| c.last_read.clone());
        if self.open.channel_files.channel != id {
            let seq = self.seqs.next();
            (self.open.channel_files).reset(String::new(), false, seq);
        }
        // What Slack counted by now, and the rows, were there before this list.
        let listed = self.convs.iter().find(|c| c.id == id);
        let listed = listed.or(self.open.window.visiting.as_ref());
        let latest = listed.and_then(|c| c.latest_ts.as_deref());
        let known = latest.into_iter().chain(msgs.last().map(|m| m.ts.as_str()));
        self.open.counted = crate::latest_pill::Counted::opened(self.seqs.next(), known);
        self.open.selected = Some(id);
        self.open.opened_fetch = self.next_fetch;
        self.open.messages.set(msgs);
        self.open.older = Older::opened(cached_older);
        self.open.gap = None;
        self.open.missed = None;
        if !self.connected {
            self.note_gap(false);
        }
    }

    /// Merges the fetched latest page (oldest first) into the shown rows (D29): rows older
    /// than the page stay when the page reaches them; otherwise the page replaces them.
    /// `cached_older`: the cache holds rows older than the page. `arrived`: messages that came
    /// in while the page was fetched; they stay. Returns the rows of a jumped window the page
    /// joined, older than the page: the cache must take them, as it now backs the rows.
    pub fn merge_latest(
        &mut self,
        page: Vec<MessageRecord>,
        has_more: bool,
        cached_older: bool,
        arrived: Vec<MessageRecord>,
    ) -> Vec<MessageRecord> {
        let mut joined = Vec::new();
        self.open.window.latest_known = true;
        if !has_more {
            // The whole history.
            self.open.messages.set(page);
            self.open.older.cached = false;
            self.open.older.on_server = false;
            self.open.window.active = false;
        } else if let Some(from) = page.first().map(|m| ts_num(&m.ts)) {
            let reaches = self
                .open
                .messages
                .last()
                .is_some_and(|m| ts_num(&m.ts) >= from);
            if reaches {
                let keep = self.open.messages.partition_point(|m| ts_num(&m.ts) < from);
                if self.open.window.active {
                    joined = self.open.messages[..keep].to_vec();
                    self.open.window.active = false;
                }
                self.open
                    .messages
                    .splice(keep..self.open.messages.len(), page);
            } else {
                self.open.messages.set(page);
                self.open.older.cached = cached_older;
                self.open.older.on_server = true;
                self.open.window.active = false;
            }
        }
        for rec in arrived {
            insert_sorted(&mut self.open.messages, rec);
        }
        joined
    }

    /// Puts an older page (oldest first) before the shown rows when they still start at
    /// `before`. Returns whether it did.
    pub fn prepend(&mut self, before: &str, page: Vec<MessageRecord>) -> bool {
        if self.open.messages.first().is_none_or(|m| m.ts != before) {
            return false;
        }
        self.open.messages.splice(0..0, page);
        true
    }
}
