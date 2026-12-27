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
        });
        self.next_fetch
    }

    /// A message that arrived live (an event or your own post): refetches in flight keep it.
    pub fn arrived(&mut self, rec: &MessageRecord) {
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

    pub fn end_fetch(&mut self, id: u64) {
        self.fetches.retain(|f| f.id != id);
    }

    /// The open list of `channel` left its newest message: not at the latest until the next
    /// `ViewedLatest`, and a mark waiting out the viewing delay is dropped (D9).
    pub fn scrolled_away(&mut self, channel: &str) {
        if self.viewed.as_ref().is_some_and(|v| v.0 == channel) {
            self.viewed = None;
        }
        if self.pending_mark.as_ref().is_some_and(|p| p.0 == channel) {
            self.pending_mark = None;
        }
    }

    /// `channel` is open and the app last reported its newest message in view (D9).
    pub fn at_latest(&self, channel: &str) -> bool {
        // Marked unread, or viewing marks nothing: what arrives stays unread too.
        self.auto_mark_allowed(channel)
            && self.shown_conversation() == Some(channel)
            && self.viewed.as_ref().is_some_and(|(c, ts)| {
                c == channel && self.messages.last().is_some_and(|m| m.ts == *ts)
            })
    }

    pub fn has_older(&self) -> bool {
        !self.messages.is_empty() && (self.older.cached || self.older.on_server)
    }

    /// Opens `id` on `msgs` (its latest cached page) and fixes the divider at its read cursor.
    /// Ends a jump; a conversation the sidebar lacks stays shown while it is the one opened.
    pub fn open(&mut self, id: String, msgs: Vec<MessageRecord>, cached_older: bool) {
        let entering = self.entering.take_if(|v| v.id == id);
        self.window = Window {
            visiting: entering.or_else(|| self.window.visiting.take().filter(|v| v.id == id)),
            ..Window::default()
        };
        // Opened again: a mark unread no longer holds off the auto read.
        if self.selected.as_deref() != Some(id.as_str()) {
            self.reads.held.remove(&id);
        }
        self.open_mark = None;
        self.bar_done = false;
        self.divider_cursor = self
            .convs
            .iter()
            .find(|c| c.id == id)
            .and_then(|c| c.last_read.clone());
        if self.channel_files.channel != id {
            self.channel_files.reset(String::new(), false);
        }
        self.selected = Some(id);
        self.messages.set(msgs);
        self.older = Older::opened(cached_older);
        self.gap = None;
        self.missed = None;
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
        self.window.latest_known = true;
        if !has_more {
            // The whole history.
            self.messages.set(page);
            self.older.cached = false;
            self.older.on_server = false;
            self.window.active = false;
        } else if let Some(from) = page.first().map(|m| ts_num(&m.ts)) {
            let reaches = self.messages.last().is_some_and(|m| ts_num(&m.ts) >= from);
            if reaches {
                let keep = self.messages.partition_point(|m| ts_num(&m.ts) < from);
                if self.window.active {
                    joined = self.messages[..keep].to_vec();
                    self.window.active = false;
                }
                self.messages.splice(keep..self.messages.len(), page);
            } else {
                self.messages.set(page);
                self.older.cached = cached_older;
                self.older.on_server = true;
                self.window.active = false;
            }
        }
        for rec in arrived {
            insert_sorted(&mut self.messages, rec);
        }
        joined
    }

    /// Puts an older page (oldest first) before the shown rows when they still start at
    /// `before`. Returns whether it did.
    pub fn prepend(&mut self, before: &str, page: Vec<MessageRecord>) -> bool {
        if self.messages.first().is_none_or(|m| m.ts != before) {
            return false;
        }
        self.messages.splice(0..0, page);
        true
    }
}
