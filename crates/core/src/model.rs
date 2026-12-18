//! In-memory state behind the view, and name lookup from it.

use crate::mrkdwn::NameLookup;
use crate::sync::{Status, ViewState};
use crate::view::{
    ChannelRow, RowContext, SendState, ThreadView, broadcast_label, rows_with_local, sidebar,
    title, ts_num,
};
use slack_store::{ConversationRecord, MessageRecord, UserRecord};
use std::collections::HashMap;

#[derive(Default)]
pub(crate) struct Model {
    pub workspace_name: String,
    pub status: Status,
    pub convs: Vec<ConversationRecord>,
    pub users: HashMap<String, UserRecord>,
    pub selected: Option<String>,
    /// Messages of the selected conversation, oldest first.
    pub messages: Vec<MessageRecord>,
    /// The signed-in user (D28).
    pub self_id: Option<String>,
    /// The selected conversation's read cursor as it was when it opened (D10).
    pub divider_cursor: Option<String>,
    /// What lies before the oldest of `messages` (D32).
    pub older: Older,
    /// The open thread pane.
    pub thread: Option<Thread>,
    /// Messages not sent yet, of every conversation (D7, D29), oldest first.
    pub local: Vec<Local>,
    pub next_local: u64,
    /// The mark waiting out the viewing delay (D9): (channel, ts).
    pub pending_mark: Option<(String, String)>,
}

/// A message being sent, or one that failed: the user's only copy of its text.
pub(crate) struct Local {
    pub id: u64,
    /// `ts`: when it was written; `text`: as it will be sent; `user`: the signed-in user.
    pub rec: MessageRecord,
    pub broadcast: bool,
    pub failed: bool,
}

/// A conversation's read state, to put back when a mark fails.
pub(crate) type ReadState = (bool, u32, Option<String>);

/// An open thread: the parent, then its replies, oldest first.
pub(crate) struct Thread {
    pub channel: String,
    pub root_ts: String,
    pub messages: Vec<MessageRecord>,
}

impl Thread {
    pub fn is(&self, channel: &str, root_ts: &str) -> bool {
        self.channel == channel && self.root_ts == root_ts
    }
}

/// The newest message of `me` among `msgs` (oldest first).
fn last_own(msgs: &[MessageRecord], me: Option<&str>) -> Option<String> {
    let me = me?;
    msgs.iter()
        .rev()
        .find(|m| m.user.as_deref() == Some(me))
        .map(|m| m.ts.clone())
}

/// Older history of the selected conversation, before the oldest shown message.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Older {
    /// The cache holds older top-level messages.
    pub cached: bool,
    /// Slack may hold older messages: no answer said otherwise since the conversation opened.
    pub on_server: bool,
    /// An older page is being fetched.
    pub loading: bool,
}

impl Older {
    /// Just opened: nothing known from Slack yet.
    pub fn opened(cached: bool) -> Self {
        Older {
            cached,
            on_server: true,
            loading: false,
        }
    }
}

impl Model {
    pub fn view(&self, tz: chrono_tz::Tz) -> ViewState {
        let names = Names::new(&self.users, &self.convs);
        let sections = sidebar(&self.convs, &names);
        let row = |id: &str| -> Option<&ChannelRow> {
            sections.iter().flat_map(|s| &s.rows).find(|r| r.id == id)
        };
        let channel_title = self
            .selected
            .as_deref()
            .and_then(row)
            .map(title)
            .unwrap_or_default();
        let ctx = RowContext {
            self_id: self.self_id.as_deref(),
            read_cursor: self.divider_cursor.as_deref(),
        };
        let last_own_ts = last_own(&self.messages, ctx.self_id);
        let channel_local = self
            .selected
            .as_deref()
            .map(|id| self.local_rows(id, None))
            .unwrap_or_default();
        let thread = self.thread.as_ref().map(|t| {
            let conv = row(&t.channel);
            ThreadView {
                channel: t.channel.clone(),
                root_ts: t.root_ts.clone(),
                title: conv.map(title).unwrap_or_default(),
                // No "New" divider in a thread.
                rows: rows_with_local(
                    &t.messages,
                    &self.local_rows(&t.channel, Some(&t.root_ts)),
                    &names,
                    tz,
                    RowContext {
                        read_cursor: None,
                        ..ctx
                    },
                ),
                broadcast_label: conv.map(broadcast_label).unwrap_or_default(),
                last_own_ts: last_own(&t.messages, ctx.self_id),
            }
        });
        let composer_placeholder = if channel_title.is_empty() {
            String::new()
        } else {
            format!("Message {channel_title}")
        };
        ViewState {
            status: self.status.clone(),
            workspace_name: self.workspace_name.clone(),
            sections,
            selected: self.selected.clone(),
            channel_title,
            messages: rows_with_local(&self.messages, &channel_local, &names, tz, ctx),
            has_older: self.has_older(),
            last_own_ts,
            composer_placeholder,
            thread,
        }
    }

    /// Local rows of a conversation (`thread`: `None`) or of one of its threads.
    fn local_rows(
        &self,
        channel: &str,
        thread: Option<&str>,
    ) -> Vec<(&MessageRecord, u64, SendState)> {
        self.local
            .iter()
            .filter(|l| l.rec.channel == channel && l.rec.thread_ts.as_deref() == thread)
            .map(|l| {
                let state = if l.failed {
                    SendState::Failed
                } else {
                    SendState::Pending
                };
                (&l.rec, l.id, state)
            })
            .collect()
    }

    /// Adds a pending message; returns its local id.
    pub fn add_local(
        &mut self,
        channel: String,
        thread_ts: Option<String>,
        text: String,
        broadcast: bool,
        ts: String,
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
            },
            broadcast,
            failed: false,
        });
        id
    }

    pub fn local_mut(&mut self, id: u64) -> Option<&mut Local> {
        self.local.iter_mut().find(|l| l.id == id)
    }

    /// Replaces local message `id` with `rec`, the message Slack posted. Shown once even when
    /// it is already there (D33). Returns the thread parent whose reply count went up.
    pub fn posted(&mut self, id: u64, rec: MessageRecord) -> Option<MessageRecord> {
        self.local.retain(|l| l.id != id);
        let channel = rec.channel.clone();
        let root = rec.thread_ts.clone().filter(|t| *t != rec.ts);
        let in_channel = root.is_none() || rec.subtype.as_deref() == Some("thread_broadcast");
        if in_channel && self.selected.as_deref() == Some(channel.as_str()) {
            insert_sorted(&mut self.messages, rec.clone());
        }
        let root = root?;
        let new_reply = match self.thread.as_mut().filter(|t| t.is(&channel, &root)) {
            Some(t) => insert_sorted(&mut t.messages, rec.clone()),
            None => true,
        };
        if !new_reply {
            return None;
        }
        let mut parent = None;
        self.update(&channel, &root, |p| {
            p.reply_count += 1;
            p.thread_ts = Some(root.clone());
            p.latest_reply = Some(rec.ts.clone());
            parent = Some(p.clone());
        });
        parent
    }

    /// Runs `f` on every loaded copy of message `ts` (channel rows and the open thread).
    /// Returns whether one was found.
    pub fn update(
        &mut self,
        channel: &str,
        ts: &str,
        mut f: impl FnMut(&mut MessageRecord),
    ) -> bool {
        let mut found = false;
        let channel_rows =
            (self.selected.as_deref() == Some(channel)).then_some(&mut self.messages);
        let thread_rows = self
            .thread
            .as_mut()
            .filter(|t| t.channel == channel)
            .map(|t| &mut t.messages);
        for rows in channel_rows.into_iter().chain(thread_rows) {
            for m in rows.iter_mut().filter(|m| m.ts == ts) {
                f(m);
                found = true;
            }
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
        let mut found = None;
        let take = |rows: &mut Vec<MessageRecord>| {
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

    /// The newest message of `channel` as far as known: the last loaded one when it is open,
    /// else the latest ts from counts.
    pub fn latest(&self, channel: &str) -> Option<String> {
        if self.selected.as_deref() == Some(channel)
            && let Some(m) = self.messages.last()
        {
            return Some(m.ts.clone());
        }
        self.convs
            .iter()
            .find(|c| c.id == channel)?
            .latest_ts
            .clone()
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

    /// Marks `channel` read up to `ts`: no unread, no mentions. Returns the state before.
    pub fn mark(&mut self, channel: &str, ts: &str) -> Option<ReadState> {
        let c = self.convs.iter_mut().find(|c| c.id == channel)?;
        let before = (c.unread, c.mentions, c.last_read.clone());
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

    /// Undoes [`Model::mark`] at `ts` when nothing moved the cursor since.
    pub fn unmark(&mut self, channel: &str, ts: &str, before: ReadState) {
        if let Some(c) = self
            .convs
            .iter_mut()
            .find(|c| c.id == channel && c.last_read.as_deref() == Some(ts))
        {
            (c.unread, c.mentions, c.last_read) = before;
        }
    }

    pub fn has_older(&self) -> bool {
        !self.messages.is_empty() && (self.older.cached || self.older.on_server)
    }

    /// Opens `id` on `msgs` (its latest cached page) and fixes the divider at its read cursor.
    pub fn open(&mut self, id: String, msgs: Vec<MessageRecord>, cached_older: bool) {
        self.divider_cursor = self
            .convs
            .iter()
            .find(|c| c.id == id)
            .and_then(|c| c.last_read.clone());
        self.selected = Some(id);
        self.messages = msgs;
        self.older = Older::opened(cached_older);
    }

    /// Merges the fetched latest page (oldest first) into the shown rows (D29): rows older
    /// than the page stay when the page reaches them; otherwise the page replaces them.
    /// `cached_older`: the cache holds rows older than the page.
    pub fn merge_latest(&mut self, page: Vec<MessageRecord>, has_more: bool, cached_older: bool) {
        if !has_more {
            // The whole history.
            self.messages = page;
            self.older.cached = false;
            self.older.on_server = false;
            return;
        }
        let Some(from) = page.first().map(|m| ts_num(&m.ts)) else {
            return;
        };
        let reaches = self.messages.last().is_some_and(|m| ts_num(&m.ts) >= from);
        if reaches {
            let keep = self.messages.partition_point(|m| ts_num(&m.ts) < from);
            self.messages.truncate(keep);
            self.messages.extend(page);
        } else {
            self.messages = page;
            self.older.cached = cached_older;
            self.older.on_server = true;
        }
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

/// Inserts `rec` in ts order unless a message with its ts is there. Returns whether it did.
fn insert_sorted(rows: &mut Vec<MessageRecord>, rec: MessageRecord) -> bool {
    if rows.iter().any(|m| m.ts == rec.ts) {
        return false;
    }
    let key = ts_num(&rec.ts);
    let at = rows.partition_point(|m| ts_num(&m.ts) <= key);
    rows.insert(at, rec);
    true
}

/// Names from cached users and conversations. A user shows as display name,
/// then real name, then handle; `None` when nothing is known.
pub(crate) struct Names<'a> {
    users: &'a HashMap<String, UserRecord>,
    channels: HashMap<&'a str, &'a str>,
}

impl<'a> Names<'a> {
    pub fn new(users: &'a HashMap<String, UserRecord>, convs: &'a [ConversationRecord]) -> Self {
        let channels = convs
            .iter()
            .filter(|c| !c.name.is_empty())
            .map(|c| (c.id.as_str(), c.name.as_str()))
            .collect();
        Self { users, channels }
    }
}

impl NameLookup for Names<'_> {
    fn user(&self, id: &str) -> Option<String> {
        let u = self.users.get(id)?;
        [&u.display_name, &u.real_name, &u.name]
            .into_iter()
            .find(|s| !s.is_empty())
            .cloned()
    }
    fn channel(&self, id: &str) -> Option<String> {
        self.channels.get(id).map(|s| s.to_string())
    }
}
