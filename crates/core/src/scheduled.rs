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
use std::collections::{HashMap, HashSet};

/// How long a locally scheduled id keeps its stored thread while Slack's list lags behind it.
pub(crate) const THREAD_GRACE_SECS: i64 = 120;

/// Why a change of a scheduled message whose thread is unknown is refused: the toast, and the
/// help of its disabled actions.
pub const THREAD_UNKNOWN: &str = "Edit this scheduled message in Slack";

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
    /// What an edit ([`crate::ScheduledCommand::EditScheduled`]) starts with: its blocks, else its text.
    pub edit_doc: crate::Doc,
    /// Reads after "Scheduled for": "tomorrow at 9:00", "Monday at 9:00", "Dec 24th at 9:00".
    pub when_label: String,
    /// Where it goes is known: edit, reschedule and send now work. False for one scheduled
    /// elsewhere or whose cache row was dropped (D9).
    pub editable: bool,
}

/// The Scheduled view: every scheduled message, soonest first.
#[derive(Debug, Clone, PartialEq)]
pub struct ScheduledView {
    pub rows: Vec<ScheduledRow>,
    pub status: ViewStatus,
    /// The last [`crate::ScheduledCommand::EditScheduled`], for the editor.
    pub edit: Option<EditStatus>,
}

/// Where an edit of scheduled message `id` stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditStatus {
    /// The edited message's id (the old one).
    pub id: String,
    /// Counts edits started: an editor waits for one newer than it saw on Save.
    pub seq: u64,
    pub outcome: EditOutcome,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditOutcome {
    Saving,
    /// Not scheduled: the old message stays, the text can be saved again.
    Failed,
    /// The new version is scheduled, even when the old one could not be deleted.
    Replaced,
}

/// A message from composer `key` was scheduled: the app clears that composer when it still
/// holds `text` (or `doc`), once per new `seq`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ComposerCleared {
    /// The composer ([`crate::composer_key`]).
    pub key: String,
    /// As typed; for a document its draft text ([`crate::Doc::to_draft`]).
    pub text: String,
    /// The document of a [`crate::ScheduledCommand::ScheduleDoc`]; `None` for typed text.
    pub doc: Option<crate::Doc>,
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
    pub cleared: Option<ComposerCleared>,
    /// Ids scheduled here, with when (unix seconds): kept from the prune for
    /// [`THREAD_GRACE_SECS`] even when the list lacks them.
    pub recent: Vec<(String, i64)>,
    pub edit: Option<EditStatus>,
    /// The `client_msg_id` "Send now" posts each with, kept between presses: Slack drops a second
    /// post under one id.
    pub posting: HashMap<String, String>,
    /// Ids whose destination (thread or top level) the cache holds.
    pub known: HashSet<String>,
}

impl Scheduled {
    pub fn find(&self, id: &str) -> Option<&ScheduledMessage> {
        self.items.iter().find(|i| i.id == id)
    }

    /// Replaces the list. An item the list answers without blocks keeps the ones it was
    /// scheduled with.
    pub fn set(&mut self, mut items: Vec<ScheduledMessage>) {
        for item in items.iter_mut().filter(|i| i.blocks.is_empty()) {
            if let Some(old) = self.items.iter().find(|o| o.id == item.id) {
                item.blocks = old.blocks.clone();
            }
        }
        self.items = items;
        self.sort();
    }

    /// After a load: `stored` holds the listed ids the cache knows. An id remembered here that
    /// the list lacks stays (the list lags a schedule made while it loaded).
    pub fn loaded_known(&mut self, stored: HashSet<String>) {
        let listed: HashSet<&str> = self.items.iter().map(|i| i.id.as_str()).collect();
        self.known.retain(|id| !listed.contains(id.as_str()));
        self.known.extend(stored);
    }

    pub fn add(&mut self, item: ScheduledMessage) {
        self.seq += 1;
        self.items.retain(|i| i.id != item.id);
        self.items.push(item);
        self.sort();
    }

    /// Notes that `id` was scheduled here at `now`.
    pub fn scheduled_here(&mut self, id: &str, now: i64) {
        self.recent.retain(|(i, _)| i != id);
        self.recent.push((id.to_string(), now));
    }

    /// The ids whose stored thread stays at `now`: those listed and those scheduled here within
    /// [`THREAD_GRACE_SECS`]. Forgets older local ones.
    pub fn thread_keep(&mut self, now: i64) -> Vec<String> {
        self.recent.retain(|(_, at)| now - at <= THREAD_GRACE_SECS);
        let listed = self.items.iter().map(|i| i.id.clone());
        listed
            .chain(self.recent.iter().map(|(i, _)| i.clone()))
            .collect()
    }

    pub fn remove(&mut self, id: &str) {
        self.seq += 1;
        self.posting.remove(id);
        self.items.retain(|i| i.id != id);
    }

    /// The edit of `id` reached `outcome`; [`EditOutcome::Saving`] starts a new one.
    pub fn edit_reached(&mut self, id: &str, outcome: EditOutcome) {
        let seq = self.edit.as_ref().map_or(0, |e| e.seq);
        self.edit = Some(EditStatus {
            id: id.to_string(),
            seq: seq + u64::from(outcome == EditOutcome::Saving),
            outcome,
        });
    }

    /// Tells the app composer `key` was cleared of what it scheduled.
    pub fn clear_composer(&mut self, key: String, out: &crate::compose::Outgoing) {
        let seq = self.cleared.as_ref().map_or(1, |c| c.seq + 1);
        self.cleared = Some(ComposerCleared {
            key,
            text: out.typed(),
            doc: out.doc().cloned(),
            seq,
        });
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
            &self.groups,
            &self.emoji,
            self.self_id.as_deref(),
            self.display,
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
                    edit_doc: crate::compose::edit_doc_of(&i.blocks, &i.text),
                    when_label: crate::schedule::sentence(crate::schedule::when_label(
                        now,
                        i.post_at,
                        tz,
                        names.clock(),
                    )),
                    editable: self.scheduled.known.contains(&i.id),
                }
            })
            .collect();
        ScheduledView {
            rows,
            status: self.scheduled.status.clone(),
            edit: self.scheduled.edit.clone(),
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

#[cfg(test)]
mod tests {
    use super::*;

    fn item(id: &str) -> ScheduledMessage {
        ScheduledMessage {
            id: id.into(),
            channel: "C1".into(),
            post_at: 0,
            text: String::new(),
            blocks: Vec::new(),
        }
    }

    #[test]
    fn scheduling_during_a_list_load_keeps_the_row_editable() {
        let mut s = Scheduled::default();
        // The load read the list and the cache; then `Qnew` was scheduled and remembered.
        s.known.extend(["Qnew".to_string(), "Qgone".to_string()]);
        s.set(vec![item("Qold"), item("Qgone")]);
        s.loaded_known(HashSet::from(["Qold".to_string()]));
        s.add(item("Qnew"));
        let editable: HashSet<&str> = s.known.iter().map(String::as_str).collect();
        // Listed ids follow the cache: `Qgone` lost its stored thread.
        assert_eq!(editable, HashSet::from(["Qnew", "Qold"]));
    }
}
