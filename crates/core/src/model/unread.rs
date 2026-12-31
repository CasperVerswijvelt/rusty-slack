//! `Model` methods: unread.

use super::*;

impl Model {
    /// Counts a new message of `channel` (top-level or broadcast) in the sidebar (D8): the
    /// latest ts moves; a message of someone else after the cursor marks unread, unless the
    /// user is at the latest of the open conversation, and raises mentions in a DM, a group DM
    /// or for a mention of the user or everyone. Returns the conversation when it changed.
    pub fn count_message(
        &mut self,
        rec: &MessageRecord,
        at_latest: bool,
    ) -> Option<ConversationRecord> {
        let me = self.self_id.clone();
        let own = me.is_some() && rec.user == me;
        let c = self.convs.iter_mut().find(|c| c.id == rec.channel)?;
        let before = c.clone();
        let key = ts_num(&rec.ts);
        if c.latest_ts.as_deref().is_none_or(|l| ts_num(l) < key) {
            c.latest_ts = Some(rec.ts.clone());
        }
        let unseen = c.last_read.as_deref().is_none_or(|r| ts_num(r) < key);
        if !own && !at_latest && unseen {
            c.unread = true;
            let dm = matches!(c.kind, ConversationKind::Im | ConversationKind::Mpim);
            if dm || me.as_deref().is_some_and(|me| mentions(&rec.text, me)) {
                c.mentions += 1;
            }
            // A DM needs no record: its peer is who wrote.
            let named = c.kind == ConversationKind::Mpim
                || (c.kind == ConversationKind::Channel
                    && me.as_deref().is_some_and(|me| mentions_user(&rec.text, me)));
            if named && let Some(user) = &rec.user {
                self.vip.section.saw(&rec.channel, user, &rec.ts);
            }
        }
        (*c != before).then(|| c.clone())
    }

    /// Slack moved the read cursor of `channel` to `ts` (`*_marked`, from any client, ours
    /// too): shown as it is, unless a local mark waits to be sent ([`Model::wished`]). Without
    /// counts, it is unread while its latest message is newer. Returns the conversation.
    pub fn marked(
        &mut self,
        channel: &str,
        ts: &str,
        unread_count: Option<u32>,
        mention_count: Option<u32>,
    ) -> Option<ConversationRecord> {
        // Read that far there, or marked unread: either way nothing is owed.
        self.reads.owed.remove(channel);
        let covers = |(c, p): &mut (String, String)| c == channel && ts_num(p) <= ts_num(ts);
        for conv in self.conversations_mut() {
            conv.pending_mark.take_if(covers);
        }
        // A kept mark Slack has after all: its counts are right.
        let kept = self.reads.kept.contains(channel);
        let wish = self.reads.wishes.get(channel).filter(|_| kept);
        let ours = wish.is_some_and(|w| ts_num(w) == ts_num(ts));
        if !self.raise_mark_all(channel, ts) && self.wished(channel) && !ours {
            return None;
        }
        self.read_elsewhere(channel, Some(ts));
        let c = self.convs.iter_mut().find(|c| c.id == channel)?;
        c.last_read = Some(ts.to_string());
        c.unread = match unread_count {
            Some(n) => n > 0,
            None => c
                .latest_ts
                .as_deref()
                .is_some_and(|l| ts_num(l) > ts_num(ts)),
        };
        c.mentions = match mention_count {
            Some(n) => n,
            None if c.unread => c.mentions,
            None => 0,
        };
        Some(c.clone())
    }

    /// `client.counts` after a (re)connect overrides the read state of every conversation it
    /// lists (D8), except one with a local mark still to send ([`ReadMarks::beside_kept`]) or whose read state changed here
    /// after the fetch noted `since` (`reads.generation`, #35). Returns the conversations that changed.
    pub fn apply_counts(&mut self, counts: &Counts, since: u64) -> Vec<ConversationRecord> {
        let by_id: HashMap<&str, &ConversationCounts> =
            counts.all().map(|c| (c.id.as_str(), c)).collect();
        self.views.set_thread_counts(counts.threads);
        // As in `marked`: after Slack's word, an owed mark could cover a mark unread.
        self.reads.owed.clear();
        let raised: HashSet<&str> = by_id
            .values()
            .filter_map(|n| Some((n.id.as_str(), n.last_read.as_deref()?)))
            .filter(|(id, ts)| self.raise_mark_all(id, ts))
            .map(|(id, _)| id)
            .collect();
        // An open conversation may have been read elsewhere while the socket was down.
        for open in self.open_channels() {
            if let Some(n) = by_id.get(open.as_str())
                && (raised.contains(open.as_str())
                    || !(self.wished(&open) || self.reads.touched_since(&open, since)))
            {
                self.read_elsewhere(&open, n.last_read.as_deref());
            }
        }
        let mut changed = Vec::new();
        let reads = &self.reads;
        for c in &mut self.convs {
            let Some(n) = by_id.get(c.id.as_str()) else {
                continue;
            };
            let before = c.clone();
            if n.latest.is_some() {
                c.latest_ts = n.latest.clone();
            }
            let touched = reads.touched_since(&c.id, since);
            let wished = reads.wishes.contains_key(&c.id);
            if wished && !touched && !raised.contains(c.id.as_str()) {
                let shown = (c.unread, c.mentions, c.last_read.take());
                let slack = (n.has_unreads, n.mention_count, n.last_read.as_deref());
                (c.unread, c.mentions, c.last_read) =
                    reads.beside_kept(&c.id, shown, slack, n.latest.as_deref());
            } else if !touched || raised.contains(c.id.as_str()) {
                c.unread = n.has_unreads;
                c.mentions = n.mention_count;
                if n.last_read.is_some() {
                    c.last_read = n.last_read.clone();
                }
            }
            if *c != before {
                changed.push(c.clone());
            }
        }
        changed
    }

    /// Adds a conversation the user joined; an existing one is replaced.
    pub fn joined(&mut self, conv: ConversationRecord) {
        let id = conv.id.clone();
        self.changes.heard_member(&id, true);
        match self.convs.iter_mut().find(|c| c.id == id) {
            Some(c) => *c = conv,
            None => self.convs.push(conv),
        }
        self.opened_by_join(&id);
    }

    /// No conversation is shown any more.
    pub(crate) fn deselect(&mut self) {
        self.open.selected = None;
        self.open.dm_pause.left(&mut self.seqs);
        let seq = self.seqs.next();
        (self.open.channel_files).reset(String::new(), false, seq);
        self.open.open_mark = None;
        // Another conversation closes the right pane (D38), none does too.
        self.close_right_pane();
        self.open.messages.clear();
        self.open.counted = Default::default();
        self.open.divider_cursor = None;
        self.open.missed = None;
        self.open.older = Older::default();
        self.open.window = Window::default();
    }

    /// The right pane, a thread or a full profile, closes.
    pub(crate) fn close_right_pane(&mut self) {
        self.open.thread = None;
        if !self.open.is_extra() {
            self.full_profile.open = None;
        }
    }

    /// Removes a conversation the user left; when open, nothing is selected any more.
    /// Returns whether it was there.
    pub fn left(&mut self, channel: &str) -> bool {
        let before = self.convs.len();
        self.convs.retain(|c| c.id != channel);
        self.changes.heard_member(channel, false);
        self.views.leave_threads(channel);
        self.put_away(channel);
        self.convs.len() != before
    }

    /// Nothing of `channel` stays open: it was left or closed.
    pub(crate) fn put_away(&mut self, channel: &str) {
        self.details.close_for(channel);
        self.drop_windows_of(channel);
        if let Some(f) = self.details.facts.get_mut(channel) {
            f.member = None;
        }
        if self.open.selected.as_deref() == Some(channel) {
            self.deselect();
        }
        if self
            .open
            .thread
            .as_ref()
            .is_some_and(|t| t.channel == channel)
        {
            self.open.thread = None;
        }
        self.drop_mark(channel);
    }

    /// The newest message of `channel` as far as known: the last loaded one in the windows
    /// that show it, else the latest ts from counts.
    pub fn latest(&self, channel: &str) -> Option<String> {
        let shown = || self.conversations().filter(|c| c.shows(channel));
        let newest = shown().filter_map(|c| c.messages.last());
        if let Some(m) = newest.max_by_key(|m| ts_num(&m.ts)) {
            return Some(m.ts.clone());
        }
        // A jumped window still loading: nothing is shown to be read.
        if shown().any(|c| c.window.newer) {
            return None;
        }
        self.convs
            .iter()
            .find(|c| c.id == channel)?
            .latest_ts
            .clone()
    }

    /// Where marking `channel` read goes: the newest of `shown`, what [`Model::latest`] gives
    /// and Slack's latest (a jumped window ends before it). `None`: nothing to mark.
    pub(crate) fn read_target(&self, channel: &str, shown: Option<String>) -> Option<String> {
        let slack = self.convs.iter().find(|c| c.id == channel);
        let slack = slack.and_then(|c| c.latest_ts.clone());
        [shown, self.latest(channel), slack]
            .into_iter()
            .flatten()
            .max_by_key(|ts| ts_num(ts))
            .filter(|ts| self.needs_mark(channel, ts))
    }

    /// Whether marking `channel` read at `ts` changes anything: it is unread, has mentions,
    /// or its cursor is older than `ts`.
    pub fn needs_mark(&self, channel: &str, ts: &str) -> bool {
        self.convs
            .iter()
            .find(|c| c.id == channel)
            .is_some_and(|c| {
                c.unread
                    || c.mentions > 0
                    || c.last_read
                        .as_deref()
                        .is_none_or(|r| ts_num(r) < ts_num(ts))
            })
    }

    /// Marks `channel` read up to `ts`: no unread, no mentions. What that covers is read in the
    /// other windows too. Returns the state before.
    pub fn mark(&mut self, channel: &str, ts: &str) -> Option<ReadState> {
        self.bars_read(channel, ts, 1);
        let c = self.convs.iter_mut().find(|c| c.id == channel)?;
        let before = (c.unread, c.mentions, c.last_read.clone());
        self.reads.touch(channel);
        c.unread = false;
        c.mentions = 0;
        if c.last_read
            .as_deref()
            .is_none_or(|r| ts_num(r) < ts_num(ts))
        {
            c.last_read = Some(ts.to_string());
        }
        Some(before)
    }
}
