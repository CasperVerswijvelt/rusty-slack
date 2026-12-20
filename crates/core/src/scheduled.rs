//! Scheduled messages (D21, D23): what the list holds, the Scheduled view's data and the
//! signal that tells the app a composer was cleared. Fetching and writing live in
//! `sync/scheduled.rs`.

use crate::media::MediaKey;
use crate::model::{Model, Names};
use crate::mrkdwn::{NameLookup, Span, parse_mrkdwn};
use crate::view::{ChannelKind, title};
use crate::view_sidebar::channel_row;
use crate::views::ViewStatus;
use slack_api::ScheduledMessage;
use std::collections::HashMap;

/// One scheduled message of the Scheduled view.
#[derive(Debug, Clone, PartialEq)]
pub struct ScheduledRow {
    /// Slack's id (`Q...`), for the row's commands.
    pub id: String,
    pub channel: String,
    /// `#name`, the person, or the group's people.
    pub channel_label: String,
    /// "in #general" or "to Ann", after the author's name.
    pub destination: String,
    /// The author: you, as on a posted message.
    pub author: String,
    pub avatar: Option<MediaKey>,
    pub spans: Vec<Span>,
    /// "Tomorrow at 9:00", "Dec 24th at 9:00".
    pub when_label: String,
}

/// The Scheduled view: every scheduled message, soonest first.
#[derive(Debug, Clone, PartialEq)]
pub struct ScheduledView {
    pub rows: Vec<ScheduledRow>,
    pub status: ViewStatus,
}

/// A message from composer `key` was scheduled: the app clears that composer when it still
/// holds `text`, once per new `seq`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ComposerCleared {
    /// The composer ([`crate::composer_key`]).
    pub key: String,
    /// As typed.
    pub text: String,
    pub seq: u64,
}

#[derive(Default)]
pub(crate) struct Scheduled {
    /// Soonest first.
    pub items: Vec<ScheduledMessage>,
    pub status: ViewStatus,
    /// The launch load was asked for.
    pub started: bool,
    /// Numbers loads and local changes: a load that started before a change is dropped.
    pub seq: u64,
    /// The thread of each message scheduled as a reply, by id (the list does not say).
    pub threads: HashMap<String, String>,
    pub cleared: Option<ComposerCleared>,
}

impl Scheduled {
    pub fn find(&self, id: &str) -> Option<&ScheduledMessage> {
        self.items.iter().find(|i| i.id == id)
    }

    /// Replaces the list.
    pub fn set(&mut self, items: Vec<ScheduledMessage>) {
        self.items = items;
        self.sort();
    }

    /// Adds `item`, a reply in `thread` when set.
    pub fn add(&mut self, item: ScheduledMessage, thread: Option<String>) {
        self.seq += 1;
        self.items.retain(|i| i.id != item.id);
        if let Some(t) = thread {
            self.threads.insert(item.id.clone(), t);
        }
        self.items.push(item);
        self.sort();
    }

    pub fn remove(&mut self, id: &str) {
        self.seq += 1;
        self.items.retain(|i| i.id != id);
        self.threads.remove(id);
    }

    /// Tells the app composer `key` was cleared of `text`.
    pub fn clear_composer(&mut self, key: String, text: String) {
        let seq = self.cleared.as_ref().map_or(1, |c| c.seq + 1);
        self.cleared = Some(ComposerCleared { key, text, seq });
    }

    fn sort(&mut self) {
        self.items
            .sort_by(|a, b| (a.post_at, &a.id).cmp(&(b.post_at, &b.id)));
    }
}

impl Model {
    /// The Scheduled view at `now` (unix seconds).
    pub(crate) fn scheduled_view(&self, now: i64, tz: chrono_tz::Tz) -> ScheduledView {
        let names = Names::new(
            &self.users,
            &self.convs,
            &self.emoji,
            self.self_id.as_deref(),
        );
        let me = self.self_id.as_deref();
        let author = me.and_then(|m| names.user(m)).unwrap_or_default();
        let avatar = me.and_then(|m| names.avatar(m)).map(MediaKey);
        let rows = self
            .scheduled
            .items
            .iter()
            .map(|i| {
                let (channel_label, in_channel) =
                    match self.convs.iter().find(|c| c.id == i.channel) {
                        Some(c) => {
                            let row = channel_row(c, &names);
                            let named = matches!(
                                row.kind,
                                ChannelKind::Channel | ChannelKind::PrivateChannel
                            );
                            (title(&row), named)
                        }
                        None => (
                            crate::mrkdwn::NameLookup::channel(&names, &i.channel)
                                .map_or_else(|| i.channel.clone(), |n| format!("#{n}")),
                            true,
                        ),
                    };
                let destination =
                    format!("{} {channel_label}", if in_channel { "in" } else { "to" });
                ScheduledRow {
                    id: i.id.clone(),
                    channel: i.channel.clone(),
                    channel_label,
                    destination,
                    author: author.clone(),
                    avatar: avatar.clone(),
                    spans: parse_mrkdwn(&i.text, &names),
                    when_label: crate::schedule::when_label(now, i.post_at, tz),
                }
            })
            .collect();
        ScheduledView {
            rows,
            status: self.scheduled.status.clone(),
        }
    }

    /// Scheduled messages in `channel`.
    pub(crate) fn scheduled_in(&self, channel: &str) -> usize {
        self.scheduled
            .items
            .iter()
            .filter(|i| i.channel == channel)
            .count()
    }
}
