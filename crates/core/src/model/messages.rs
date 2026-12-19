//! `Model` methods: messages.

use super::*;

impl Model {
    /// Adds a pending message; returns its local id.
    pub fn add_local(
        &mut self,
        channel: String,
        thread_ts: Option<String>,
        text: String,
        broadcast: bool,
        ts: String,
        draft: u64,
    ) -> u64 {
        self.next_local += 1;
        let id = self.next_local;
        self.local.push(Local {
            id,
            rec: MessageRecord {
                channel,
                ts,
                user: self.self_id.clone(),
                text,
                edited: false,
                reply_count: 0,
                subtype: None,
                author_name: None,
                thread_ts,
                latest_reply: None,
                reactions: Vec::new(),
                files: Vec::new(),
                attachments: Vec::new(),
                blocks: Vec::new(),
                pinned_to: Vec::new(),
            },
            broadcast,
            failed: false,
            draft,
            echo: None,
            echo_by_text: false,
        });
        id
    }

    pub fn local_mut(&mut self, id: u64) -> Option<&mut Local> {
        self.local.iter_mut().find(|l| l.id == id)
    }

    /// Replaces local message `id` with `rec`, the message Slack posted. Shown once even when
    /// it is already there (D33). Another row that took its echo shows again. Returns the
    /// thread parent whose reply count went up.
    pub fn posted(&mut self, id: u64, rec: MessageRecord) -> Option<MessageRecord> {
        self.local.retain(|l| l.id != id);
        self.confirmed(rec)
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
        if self.recent_posts.len() == RECENT_POSTS {
            self.recent_posts.pop_front();
        }
        self.recent_posts
            .push_back((rec.channel.clone(), rec.ts.clone()));
        self.arrived(&rec);
        let channel = rec.channel.clone();
        let root = rec.thread_ts.clone().filter(|t| *t != rec.ts);
        let in_channel = root.is_none() || rec.subtype.as_deref() == Some("thread_broadcast");
        if in_channel && self.shows_latest(&channel) {
            insert_sorted(&mut self.messages, rec.clone());
        }
        let root = root?;
        if let Some(t) = self.thread.as_mut().filter(|t| t.is(&channel, &root)) {
            insert_sorted(&mut t.messages, rec.clone());
        }
        self.reply_added(&channel, &root, &rec.ts)
    }

    /// Counts reply `ts` on the loaded copies of parent `root`, once: only a reply newer than
    /// the parent's latest raises its count. Returns the updated parent.
    pub fn reply_added(&mut self, channel: &str, root: &str, ts: &str) -> Option<MessageRecord> {
        let mut parent = None;
        self.update(channel, root, |p| {
            if p.latest_reply
                .as_deref()
                .is_some_and(|l| ts_num(l) >= ts_num(ts))
            {
                return;
            }
            p.reply_count += 1;
            p.thread_ts = Some(root.to_string());
            p.latest_reply = Some(ts.to_string());
            parent = Some(p.clone());
        });
        parent
    }

    /// Hides the pending message the own message `rec` echoes (D33): in its conversation and
    /// thread, the oldest unsent one with the same text (links compared by what they show,
    /// as Slack auto-links), else the oldest unsent one without an echo. A text match also
    /// takes a row hidden by a fallback echo; that earlier message then shows as sent. Else a
    /// failed row with the same text is dropped: Slack took it, the answer was lost. The
    /// echo of a message already posted changes nothing.
    pub fn echoed(&mut self, rec: &MessageRecord) {
        if self
            .recent_posts
            .iter()
            .any(|(c, ts)| *c == rec.channel && *ts == rec.ts)
        {
            return;
        }
        let thread = rec.thread_ts.as_deref().filter(|t| *t != rec.ts);
        let here = |l: &Local| l.rec.channel == rec.channel && l.rec.thread_ts.as_deref() == thread;
        let unsent = |l: &Local| !l.failed && here(l);
        let shown = unlinked(&rec.text);
        let by_text = self
            .local
            .iter()
            .position(|l| unsent(l) && !l.echo_by_text && unlinked(&l.rec.text) == shown);
        let failed = self
            .local
            .iter()
            .position(|l| l.failed && here(l) && unlinked(&l.rec.text) == shown);
        if let (None, Some(i)) = (by_text, failed) {
            self.local.remove(i);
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

    /// Runs `f` on every loaded copy of message `ts` (channel rows and the open thread).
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
        let mut found = false;
        if self.selected.as_deref() == Some(channel) {
            found |= self.messages.update(ts, &mut f);
        }
        if let Some(t) = self.thread.as_mut().filter(|t| t.channel == channel) {
            found |= t.messages.update(ts, &mut f);
        }
        found
    }

    /// A loaded copy of message `ts`.
    pub fn find(&self, channel: &str, ts: &str) -> Option<&MessageRecord> {
        let channel_rows = (self.selected.as_deref() == Some(channel)).then_some(&self.messages);
        let thread_rows = self
            .thread
            .as_ref()
            .filter(|t| t.channel == channel)
            .map(|t| &t.messages);
        channel_rows
            .into_iter()
            .chain(thread_rows)
            .flat_map(|rows| rows.iter())
            .find(|m| m.ts == ts)
    }

    /// Removes every loaded copy of message `ts`; returns it and whether it was in the
    /// channel rows and in the thread, to put back with [`Model::restore`].
    pub fn remove(&mut self, channel: &str, ts: &str) -> Option<(MessageRecord, bool, bool)> {
        for f in &mut self.fetches {
            f.arrived.retain(|r| r.channel != channel || r.ts != ts);
        }
        let mut found = None;
        let take = |rows: &mut Messages| {
            let at = rows.iter().position(|m| m.ts == ts)?;
            Some(rows.remove(at))
        };
        let mut in_channel = false;
        if self.selected.as_deref() == Some(channel)
            && let Some(m) = take(&mut self.messages)
        {
            in_channel = true;
            found = Some(m);
        }
        let mut in_thread = false;
        if let Some(t) = self.thread.as_mut().filter(|t| t.channel == channel)
            && let Some(m) = take(&mut t.messages)
        {
            in_thread = true;
            found = Some(m);
        }
        found.map(|m| (m, in_channel, in_thread))
    }

    /// Puts back a message [`Model::remove`] took, where it still fits.
    pub fn restore(&mut self, rec: MessageRecord, in_channel: bool, in_thread: bool) {
        let channel = rec.channel.clone();
        if in_channel && self.selected.as_deref() == Some(channel.as_str()) {
            insert_sorted(&mut self.messages, rec.clone());
        }
        if in_thread
            && let Some(t) = self.thread.as_mut().filter(|t| t.channel == channel)
            && (t.root_ts == rec.ts || rec.thread_ts.as_deref() == Some(t.root_ts.as_str()))
        {
            insert_sorted(&mut t.messages, rec);
        }
    }
}
