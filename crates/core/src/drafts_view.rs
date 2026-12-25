//! The "Drafts & sent" view: its rows, and what the model keeps for them beside the texts.

use crate::drafts::split_composer_key;
use crate::media::MediaKey;
use crate::model::{Model, Names};
use crate::notify::{plain, truncate};
use crate::record::recorded_at;
use crate::richtext::Doc;
use crate::search_state::rows::{SearchRow, row as search_row};
use crate::view::{ChannelKind, title};
use crate::view_sidebar::channel_row;
use crate::views::{DraftsTab, ViewKind, dm_time_label};
use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// The New message pane's key: it never saves a draft, so a stray one is not listed.
const NEW_MESSAGE: &str = "new-message";

/// The commands of the view, [`crate::Command::Drafts`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DraftsCommand {
    /// The unsent recordings of this workspace ([`crate::record::Records::unsent_of`]),
    /// replacing the ones sent before.
    Recordings(Vec<UnsentRecording>),
    /// The next page of the Sent tab. Nothing after a failed one: that is
    /// [`DraftsCommand::RetrySent`].
    LoadMoreSent,
    /// Asks again for the page of the Sent tab that failed.
    RetrySent,
}

/// A recording made and not sent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnsentRecording {
    /// Its composer ([`crate::composer_key`]).
    pub key: String,
    pub id: String,
    pub seconds: u32,
    /// Being written or sent: it cannot be discarded.
    pub busy: bool,
}

/// The recording of a [`DraftRow`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DraftRecording {
    pub id: String,
    pub seconds: u32,
    pub busy: bool,
}

/// One row of the Drafts tab: the text and the recording of one composer.
#[derive(Debug, Clone, PartialEq)]
pub struct DraftRow {
    pub key: String,
    /// `None` for a conversation not known: nothing opens or sends it.
    pub channel: Option<String>,
    /// The thread of a reply composer's draft.
    pub thread_ts: Option<String>,
    /// "#general", the person, "Thread in #general" or "Unknown conversation".
    pub title: String,
    pub kind: ChannelKind,
    /// The person's profile image, for a DM.
    pub avatar: Option<MediaKey>,
    pub recording: Option<DraftRecording>,
    /// One line of plain words; empty for a recording alone.
    pub text: String,
    /// When it last changed: the time today, "Yesterday", the weekday, else the date.
    pub time: String,
    /// Its conversation has a message box to send from.
    pub can_send: bool,
}

/// The Sent tab.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SentList {
    /// Newest first.
    pub rows: Vec<SearchRow>,
    /// [`DraftsCommand::LoadMoreSent`] has a page to load.
    pub more: bool,
    pub loading_more: bool,
    /// Why the next page failed; the rows stay.
    pub more_error: Option<String>,
}

/// What the model keeps of drafts beside their texts ([`Model::drafts`]).
#[derive(Default)]
pub(crate) struct DraftMeta {
    /// When each draft last changed, in milliseconds.
    at: HashMap<String, i64>,
    recordings: Vec<UnsentRecording>,
    /// Bumped by every change of a draft or a recording.
    generation: u64,
}

fn listed(key: &str) -> bool {
    split_composer_key(key).0 != NEW_MESSAGE
}

impl Model {
    /// The drafts of the cache, as [`slack_store::Store::drafts_timed`] reads them.
    pub(crate) fn load_drafts(&mut self, drafts: Vec<(String, String, i64)>) {
        let at = drafts.iter().map(|(k, _, at)| (k.clone(), *at));
        self.draft_meta.at = at.collect();
        let texts = drafts.into_iter().map(|(k, text, _)| (k, text));
        self.drafts = Arc::new(texts.collect());
        self.draft_meta.generation += 1;
    }

    /// Shows `text` as the draft of composer `key`; blank text removes it. Returns whether
    /// anything on screen changes: the key gained or lost its draft, or the view lists it.
    pub(crate) fn set_draft(&mut self, key: &str, text: &str) -> bool {
        let blank = text.trim().is_empty();
        let had = self.drafts.get(key);
        if had.map(String::as_str) == (!blank).then_some(text) {
            return false;
        }
        let gained_or_lost = had.is_some() == blank;
        let drafts = Arc::make_mut(&mut self.drafts);
        if blank {
            drafts.remove(key);
            self.draft_meta.at.remove(key);
        } else {
            drafts.insert(key.to_string(), text.to_string());
            let now = chrono::Utc::now().timestamp_millis();
            self.draft_meta.at.insert(key.to_string(), now);
        }
        self.draft_meta.generation += 1;
        gained_or_lost || self.views.shown == Some(ViewKind::Drafts(DraftsTab::Drafts))
    }

    /// Takes the workspace's unsent recordings; whether they changed.
    pub(crate) fn set_recordings(&mut self, list: Vec<UnsentRecording>) -> bool {
        if self.draft_meta.recordings == list {
            return false;
        }
        self.draft_meta.recordings = list;
        self.draft_meta.generation += 1;
        true
    }

    fn recording_of(&self, key: &str) -> Option<&UnsentRecording> {
        self.draft_meta.recordings.iter().find(|r| r.key == key)
    }

    /// The composers with a text or a recording to list.
    pub(crate) fn draft_keys(&self) -> HashSet<&str> {
        let recordings = self.draft_meta.recordings.iter().map(|r| r.key.as_str());
        let texts = self.drafts.keys().map(String::as_str);
        texts.chain(recordings).filter(|k| listed(k)).collect()
    }

    /// Whether the conversation of a draft is known, and has a message box.
    fn destination(&self, channel: &str) -> (bool, bool) {
        if self.details_conv(channel).is_some() {
            (true, self.composer_bar(channel).is_none())
        } else {
            // One only the channel lists know: you are not in it, or it is archived.
            (self.channels.find(channel).is_some(), false)
        }
    }

    /// What the Drafts tab depends on that no other part of its build key covers.
    pub(crate) fn drafts_key(&self) -> (u64, Vec<(bool, bool)>) {
        let mut keys: Vec<&str> = self.draft_keys().into_iter().collect();
        keys.sort_unstable();
        let states = keys
            .iter()
            .map(|k| self.destination(split_composer_key(k).0))
            .collect();
        (self.draft_meta.generation, states)
    }

    pub(crate) fn draft_rows(&self, now: i64, tz: chrono_tz::Tz) -> Vec<DraftRow> {
        let names = Names::new(
            &self.users,
            &self.convs,
            &self.groups,
            &self.emoji,
            self.self_id.as_deref(),
            self.display,
        );
        let edited = |key: &str| -> i64 {
            let text = self.draft_meta.at.get(key).copied();
            text.or_else(|| {
                let id = &self.recording_of(key)?.id;
                Some(recorded_at(id)?.timestamp_millis())
            })
            .unwrap_or(0)
        };
        let mut keys: Vec<(i64, &str)> = self
            .draft_keys()
            .into_iter()
            .map(|k| (edited(k), k))
            .collect();
        keys.sort_unstable_by_key(|&(at, key)| (Reverse(at), key));
        keys.into_iter()
            .map(|(at, key)| {
                let (channel, root) = split_composer_key(key);
                let (known, can_send) = self.destination(channel);
                let conv = self.details_conv(channel);
                let row = conv.map(|c| channel_row(c, &names));
                let (name, kind) = match (&row, self.channels.find(channel)) {
                    (Some(r), _) => (Some(title(r)), r.kind),
                    (None, Some(info)) => {
                        let kind = match info.is_private {
                            true => ChannelKind::PrivateChannel,
                            false => ChannelKind::Channel,
                        };
                        (Some(format!("#{}", info.name)), kind)
                    }
                    (None, None) => (None, ChannelKind::Channel),
                };
                let title = match name {
                    Some(name) if root.is_some() => format!("Thread in {name}"),
                    Some(name) => name,
                    None => "Unknown conversation".into(),
                };
                let text = self.drafts.get(key).map_or_else(String::new, |d| {
                    truncate(&plain(&Doc::from_draft(d).to_mrkdwn(), &names))
                });
                DraftRow {
                    key: key.into(),
                    channel: known.then(|| channel.into()),
                    thread_ts: root.map(Into::into),
                    title,
                    kind,
                    avatar: row.and_then(|r| r.avatar),
                    recording: self.recording_of(key).map(|r| DraftRecording {
                        id: r.id.clone(),
                        seconds: r.seconds,
                        busy: r.busy,
                    }),
                    text,
                    time: dm_time_label(&(at / 1000).to_string(), now, tz, self.display.clock),
                    can_send,
                }
            })
            .collect()
    }

    pub(crate) fn sent_list(&self, tz: chrono_tz::Tz) -> SentList {
        let names = Names::new(
            &self.users,
            &self.convs,
            &self.groups,
            &self.emoji,
            self.self_id.as_deref(),
            self.display,
        );
        let sent = &self.views.sent;
        SentList {
            rows: sent
                .matches()
                .into_iter()
                .map(|m| search_row(m, &names, &self.convs, tz))
                .collect(),
            more: sent.has_more(),
            loading_more: sent.loading_more,
            more_error: sent.more_error.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use slack_store::{ConversationKind, ConversationRecord};

    #[test]
    fn an_archived_channel_cannot_send() {
        let mut m = Model::default();
        m.convs.push(ConversationRecord {
            id: "C1".into(),
            name: "general".into(),
            kind: ConversationKind::Channel,
            is_private: false,
            unread: false,
            mentions: 0,
            latest_ts: None,
            dm_peer: None,
            mpim_members: vec![],
            last_read: None,
        });
        m.load_drafts(vec![("C1".into(), "words".into(), 1)]);
        let before = m.drafts_key();
        assert!(m.draft_rows(0, chrono_tz::UTC)[0].can_send);
        m.details.facts.entry("C1".into()).or_default().archived = true;
        let row = &m.draft_rows(0, chrono_tz::UTC)[0];
        assert_eq!((row.can_send, row.channel.as_deref()), (false, Some("C1")));
        assert_ne!(m.drafts_key(), before, "the view builds again");
    }
}
