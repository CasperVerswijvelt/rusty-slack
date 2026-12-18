//! In-memory state behind the view, and name lookup from it.

use crate::mrkdwn::NameLookup;
use crate::sync::{Status, ViewState};
use crate::view::{
    ChannelRow, RowContext, ThreadView, broadcast_label, message_rows, sidebar, title, ts_num,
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
}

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
        let thread = self.thread.as_ref().map(|t| {
            let conv = row(&t.channel);
            ThreadView {
                channel: t.channel.clone(),
                root_ts: t.root_ts.clone(),
                title: conv.map(title).unwrap_or_default(),
                // No "New" divider in a thread.
                rows: message_rows(
                    &t.messages,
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
            messages: message_rows(&self.messages, &names, tz, ctx),
            has_older: self.has_older(),
            last_own_ts,
            composer_placeholder,
            thread,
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
