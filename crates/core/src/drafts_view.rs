//! The "Drafts & sent" view: its rows, and what the model keeps for them beside the texts.

use crate::compose::Outgoing;
use crate::display::HourClock;
use crate::drafts::{composer_key, split_composer_key};
use crate::media::MediaKey;
use crate::model::{Local, Model, Names};
use crate::mrkdwn::Span;
use crate::notify::{plain, plain_lines, truncate};
use crate::record::recorded_at;
use crate::richtext::{Doc, DocBlock, Inline};
use crate::saved_drafts::SavedDraftCommand;
use crate::search_state::full_stamp;
use crate::search_state::rows::{SearchRow, SearchSpan, row as search_row};
use crate::view::{ChannelKind, title, ts_num};
use crate::view_sidebar::channel_row;
use crate::views::{DraftsTab, ViewKind, dm_time_label};
use chrono::DateTime;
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
    Saved(SavedDraftCommand),
}

/// The saved draft of a [`DraftRow`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SavedRef {
    pub id: i64,
    /// Its box holds nothing that would be sent along.
    pub can_send: bool,
}

/// A recording made and not sent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnsentRecording {
    /// Its composer ([`crate::composer_key`]).
    pub key: String,
    pub id: String,
    pub seconds: u32,
    /// "Voice clip, 0:12".
    pub label: String,
    /// Being written or sent: it cannot be discarded.
    pub busy: bool,
}

/// The recording of a [`DraftRow`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DraftRecording {
    pub id: String,
    pub seconds: u32,
    pub label: String,
    pub busy: bool,
}

/// One row of the Drafts tab: the text and the recording of one composer, or a failed message.
#[derive(Debug, Clone, PartialEq)]
pub struct DraftRow {
    /// Its composer's key; for a failed message a key of its own.
    pub key: String,
    /// The local id of a message that was not sent. It goes with
    /// [`crate::Command::DiscardFailed`]; the draft commands are not for it.
    pub failed: Option<u64>,
    /// Set for a saved draft, which has a key of its own. Without a box to send from,
    /// `channel` is `None`: there is none to open it in.
    pub saved: Option<SavedRef>,
    /// `None` for a draft nothing opens or sends: its conversation is not known, or it is a
    /// thread of a channel you are not in.
    pub channel: Option<String>,
    /// The thread of a reply composer's draft.
    pub thread_ts: Option<String>,
    /// "#general", the person, "Thread in #general" or "Unknown conversation".
    pub title: String,
    pub kind: ChannelKind,
    /// The person's profile image, for a DM.
    pub avatar: Option<MediaKey>,
    pub recording: Option<DraftRecording>,
    /// Files waiting in its composer: they go along with Send.
    pub files: u32,
    /// GIFs waiting there; never next to files.
    pub gifs: u32,
    /// Why a known conversation's draft cannot be opened.
    pub note: Option<String>,
    /// One line of plain words; empty for a recording or a GIF alone.
    pub text: String,
    /// All of the text, lines kept, for a draft that cannot be sent: there may be no message
    /// box to show it, so the row shows it whole and copies it.
    pub full: Option<String>,
    /// The plain text the row's menu copies: `full`, and all of a saved draft.
    pub copy: Option<String>,
    /// When it last changed: the time today, "Yesterday", the weekday, else the date.
    pub time: String,
    /// The tooltip of `time`.
    pub full_time: String,
    /// Its conversation has a message box to send from.
    pub can_send: bool,
}

/// The tooltip of a row's time, from milliseconds.
fn full_time(at: i64, tz: chrono_tz::Tz, clock: HourClock) -> String {
    let local = DateTime::from_timestamp_millis(at).unwrap_or_default();
    full_stamp(&local.with_timezone(&tz), clock)
}

impl DraftRow {
    /// "1 file", "2 files" or "1 GIF"; `None` with none waiting.
    pub fn files_label(&self) -> Option<String> {
        match (self.files, self.gifs) {
            (0, 0) => None,
            (0, 1) => Some("1 GIF".into()),
            (0, n) => Some(format!("{n} GIFs")),
            (1, _) => Some("1 file".into()),
            (n, _) => Some(format!("{n} files")),
        }
    }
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
    /// Pages answered: another one may be asked for after each.
    pub answers: u64,
}

/// What the model keeps of drafts beside their texts ([`Model::drafts`]).
#[derive(Default)]
pub(crate) struct DraftMeta {
    /// When each draft last changed, in milliseconds.
    at: HashMap<String, i64>,
    recordings: Vec<UnsentRecording>,
    /// Drafts whose text was submitted and not edited since: not listed. Such a draft stays
    /// stored only while the outbox has no copy of the message.
    submitted: HashSet<String>,
    /// Bumped by every change of a draft or a recording.
    generation: u64,
}

/// What a draft's row can do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Destination {
    open: bool,
    send: bool,
    note: Option<String>,
}

/// [`Model::drafts_key`]: the drafts' generation, what each can do with its files and GIFs, and
/// the failed messages.
pub(crate) type DraftsKey = (u64, Vec<(Destination, (u32, u32))>, Vec<(u64, Destination)>);

/// The one line a row shows of draft `text`.
fn draft_line(text: &str, names: &Names) -> String {
    truncate(&plain(&Doc::from_draft(text).to_mrkdwn(), names))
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
    /// anything on screen changes: the key gained or lost its draft, or the Drafts tab draws it
    /// differently.
    pub(crate) fn set_draft(&mut self, key: &str, text: &str) -> bool {
        self.set_draft_at(key, text, chrono::Utc::now().timestamp_millis())
    }

    fn set_draft_at(&mut self, key: &str, text: &str, now: i64) -> bool {
        let blank = text.trim().is_empty();
        let listed_again = self.draft_meta.submitted.remove(key);
        self.draft_meta.generation += u64::from(listed_again);
        let had = self.drafts.get(key);
        if had.map(String::as_str) == (!blank).then_some(text) {
            return listed_again;
        }
        let gained_or_lost = had.is_some() == blank;
        let before = self.draft_meta.at.get(key);
        let same_minute = before.is_some_and(|at| at / 60_000 == now / 60_000);
        let drafts = Arc::make_mut(&mut self.drafts);
        if blank {
            drafts.remove(key);
            self.draft_meta.at.remove(key);
        } else {
            drafts.insert(key.to_string(), text.to_string());
            self.draft_meta.at.insert(key.to_string(), now);
        }
        self.draft_meta.generation += 1;
        gained_or_lost
            || listed_again
            || (self.views.shown == Some(ViewKind::Drafts(DraftsTab::Drafts))
                && !(same_minute && self.draft_drawn(key, text)))
    }

    /// Whether the built Drafts tab already has `key` on top with the line of `text`, and draws
    /// no more of it than that line.
    fn draft_drawn(&self, key: &str, text: &str) -> bool {
        let top = self.views.built_view().and_then(|d| d.drafts().first());
        let names = Names::new(
            &self.users,
            &self.convs,
            &self.groups,
            &self.emoji,
            self.self_id.as_deref(),
            self.display,
        );
        top.is_some_and(|r| r.key == key && r.full.is_none() && r.text == draft_line(text, &names))
    }

    /// The text of composer `key` is on its way out.
    pub(crate) fn draft_submitted(&mut self, key: &str) {
        if self.draft_meta.submitted.insert(key.to_string()) {
            self.draft_meta.generation += 1;
        }
    }

    /// What composer `key` submitted did not go: its draft is one again.
    pub(crate) fn draft_returned(&mut self, key: &str) {
        if self.draft_meta.submitted.remove(key) {
            self.draft_meta.generation += 1;
        }
    }

    /// [`crate::ViewState::drafts`]. A text on its way out is none: no box fills with it again,
    /// so nothing puts it aside as a saved draft.
    pub(crate) fn shown_drafts(&self) -> Arc<HashMap<String, String>> {
        let submitted = &self.draft_meta.submitted;
        if !submitted.iter().any(|k| self.drafts.contains_key(k)) {
            return self.drafts.clone();
        }
        let mut shown = HashMap::clone(&self.drafts);
        shown.retain(|key, _| !submitted.contains(key));
        Arc::new(shown)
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

    /// The saved drafts, as [`slack_store::Store::saved_drafts`] reads them.
    pub(crate) fn set_saved_drafts(&mut self, list: Vec<slack_store::SavedDraftRecord>) {
        self.saved.list = list;
        self.draft_meta.generation += 1;
    }

    fn recording_of(&self, key: &str) -> Option<&UnsentRecording> {
        self.draft_meta.recordings.iter().find(|r| r.key == key)
    }

    /// When the files waiting in composer `key` were added, or its GIFs whose channel is archived
    /// (no box shows them): the Drafts tab lists those also without a text.
    fn waiting_since(&self, key: &str) -> Option<i64> {
        let c = (self.uploads.composers.get(key)).filter(|c| c.send.is_none())?;
        let gifs = !c.gifs.is_empty() && self.refuses_sends(split_composer_key(key).0);
        let files = c.files.iter().map(|f| f.added_at).max();
        files.or(gifs.then_some(c.gifs_at))
    }

    /// The composers with a text, a recording, files or a GIF nothing else shows to list.
    pub(crate) fn draft_keys(&self) -> HashSet<&str> {
        let submitted = &self.draft_meta.submitted;
        let recordings = (self.draft_meta.recordings.iter())
            .filter(|r| !(r.busy && submitted.contains(&r.key)))
            .map(|r| r.key.as_str());
        let texts = self.drafts.keys().filter(|k| !submitted.contains(*k));
        let texts = texts.map(String::as_str);
        let waiting = self.uploads.composers.keys().map(String::as_str);
        let waiting = waiting.filter(|k| self.waiting_since(k).is_some());
        texts
            .chain(recordings)
            .chain(waiting)
            .filter(|k| listed(k))
            .collect()
    }

    /// The messages that were not sent, with the key of the composer each came from.
    pub(crate) fn failed_messages(&self) -> impl Iterator<Item = (&Local, String)> {
        let failed = self.local.iter().filter(|l| l.failed);
        failed.map(|l| {
            let key = composer_key(&l.rec.channel, l.rec.thread_ts.as_deref());
            (l, key)
        })
    }

    /// How many rows the Drafts tab has.
    pub(crate) fn draft_count(&self) -> usize {
        self.draft_keys().len() + self.saved.list.len() + self.failed_messages().count()
    }

    /// What draft `key` can do, as its conversation is known.
    fn destination(&self, key: &str) -> Destination {
        let (channel, root) = split_composer_key(key);
        let conv = self.details_conv(channel);
        // One only the channel lists know: you are not in it, or it is archived. Its thread
        // cannot be opened from here.
        let listed = self.listed_channel(channel);
        let thread_away = root.is_some() && conv.is_none();
        let note = |c: &slack_api::ChannelInfo| match c.is_archived {
            true => format!("#{} is archived, so this thread cannot be opened.", c.name),
            false => format!("Join #{} to open this thread.", c.name),
        };
        Destination {
            open: !thread_away && (conv.is_some() || listed.is_some()),
            // An archived channel never opened has no bar, and still takes nothing.
            send: conv.is_some()
                && self.composer_bar(channel).is_none()
                && !self.refuses_sends(channel),
            note: listed.filter(|_| thread_away).map(note),
        }
    }

    /// The files and the GIFs waiting in composer `key`, none of them on its way.
    fn waiting_files(&self, key: &str) -> (u32, u32) {
        let composer = self.uploads.composers.get(key);
        let waiting = composer.filter(|c| c.send.is_none());
        waiting.map_or((0, 0), |c| (c.files.len() as u32, c.gifs.len() as u32))
    }

    /// Whether files, GIFs or a recording wait in composer `key`: a Send takes them along.
    fn holds_more(&self, key: &str) -> bool {
        self.waiting_files(key) != (0, 0) || self.recording_of(key).is_some()
    }

    /// What the Drafts tab depends on that no other part of its build key covers.
    pub(crate) fn drafts_key(&self) -> DraftsKey {
        let mut keys: Vec<&str> = self.draft_keys().into_iter().collect();
        keys.sort_unstable();
        let states = keys
            .iter()
            .map(|k| (self.destination(k), self.waiting_files(k)))
            .collect();
        let failed = self.failed_messages();
        let failed = failed.map(|(l, k)| (l.id, self.destination(&k)));
        // The saved drafts go by their ids, which failed messages share: told apart by sign.
        let saved = self.saved.list.iter();
        let saved = saved.map(|d| {
            let held = u64::from(self.holds_more(&d.key));
            (held << 63 | d.id as u64, self.destination(&d.key))
        });
        (
            self.draft_meta.generation,
            states,
            failed.chain(saved).collect(),
        )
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
            .or_else(|| self.waiting_since(key))
            .unwrap_or(0)
        };
        // From the document: read as mrkdwn, typed markers would be taken as markup.
        let plain = |draft: &str| {
            let pill = |i: &Inline| {
                let blocks = vec![DocBlock::Paragraph(vec![i.clone()])];
                plain_lines(&Doc { blocks }.to_mrkdwn(), &names)
            };
            Doc::from_draft(draft).to_plain(pill)
        };
        let row = |at: i64, key: &str, kept: Option<&str>| -> DraftRow {
            let (channel, root) = split_composer_key(key);
            let dest = self.destination(key);
            let conv = self.details_conv(channel);
            let row = conv.map(|c| channel_row(c, &names));
            let (name, kind) = match (&row, self.listed_channel(channel)) {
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
            let (files, gifs) = self.waiting_files(key);
            let title = match name {
                Some(name) if root.is_some() => format!("Thread in {name}"),
                Some(name) => name,
                None => "Unknown conversation".into(),
            };
            let text = kept.map_or_else(String::new, |d| draft_line(d, &names));
            let full = kept.filter(|_| !dest.send).map(plain);
            DraftRow {
                key: key.into(),
                failed: None,
                saved: None,
                channel: dest.open.then(|| channel.into()),
                thread_ts: root.map(Into::into),
                title,
                kind,
                avatar: row.and_then(|r| r.avatar),
                recording: self.recording_of(key).map(|r| DraftRecording {
                    id: r.id.clone(),
                    seconds: r.seconds,
                    label: r.label.clone(),
                    busy: r.busy,
                }),
                files,
                gifs,
                note: dest.note,
                text,
                copy: full.clone(),
                full,
                time: dm_time_label(&(at / 1000).to_string(), now, tz, self.display.clock),
                full_time: full_time(at, tz, self.display.clock),
                can_send: dest.send,
            }
        };
        let drafts = self.draft_keys().into_iter().map(|key| {
            let at = edited(key);
            let kept = self.drafts.get(key).map(String::as_str);
            let kept = kept.filter(|_| !self.draft_meta.submitted.contains(key));
            (at, row(at, key, kept))
        });
        let failed = self.failed_messages().map(|(l, key)| {
            let at = ts_num(&l.rec.ts).0 * 1000;
            let text = l.out.as_ref().map(Outgoing::typed).unwrap_or_default();
            let gifs = l.rich.as_ref().map_or(0, |r| r.gifs.len() as u32);
            let row = DraftRow {
                key: format!("failed-{}", l.id),
                failed: Some(l.id),
                recording: None,
                files: 0,
                gifs,
                ..row(at, &key, Some(&text))
            };
            (at, row)
        });
        let saved = self.saved.list.iter().map(|d| {
            let row = row(d.updated_at, &d.key, Some(&d.text));
            let saved = SavedRef {
                id: d.id,
                can_send: row.can_send && !self.holds_more(&d.key),
            };
            let row = DraftRow {
                key: format!("saved-{}", d.id),
                saved: Some(saved),
                channel: row.channel.filter(|_| row.can_send),
                recording: None,
                files: 0,
                gifs: 0,
                copy: Some(plain(&d.text)),
                ..row
            };
            (d.updated_at, row)
        });
        let mut rows: Vec<(i64, DraftRow)> = drafts.chain(failed).chain(saved).collect();
        rows.sort_unstable_by(|(a, x), (b, y)| (b, &x.key).cmp(&(a, &y.key)));
        rows.into_iter().map(|(_, row)| row).collect()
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
                .map(|m| {
                    let mut row = search_row(m, &names, &self.convs, tz);
                    // A file or a voice clip on its own.
                    if row.spans.is_empty() {
                        let names = m.files.join(", ");
                        let text = if names.is_empty() {
                            "File".into()
                        } else {
                            names
                        };
                        let span = Span::Text {
                            text,
                            style: Default::default(),
                        };
                        row.spans = vec![SearchSpan {
                            span,
                            highlights: Vec::new(),
                        }];
                    }
                    row
                })
                .collect(),
            more: sent.has_more(),
            loading_more: sent.loading_more,
            more_error: sent.more_error.clone(),
            answers: sent.answers,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use slack_store::{ConversationKind, ConversationRecord};

    fn channel(id: &str) -> ConversationRecord {
        ConversationRecord {
            id: id.into(),
            name: "general".into(),
            kind: ConversationKind::Channel,
            is_private: false,
            unread: false,
            mentions: 0,
            latest_ts: None,
            dm_peer: None,
            mpim_members: vec![],
            last_read: None,
        }
    }

    #[test]
    fn an_archived_channel_cannot_send() {
        let mut m = Model::default();
        m.convs.push(channel("C1"));
        m.load_drafts(vec![("C1".into(), "words".into(), 1)]);
        let before = m.drafts_key();
        assert!(m.draft_rows(0, chrono_tz::UTC)[0].can_send);
        // Archived with its facts not loaded: no bar, and still nothing to send.
        m.settle_archived("C1", true);
        assert!(!m.draft_rows(0, chrono_tz::UTC)[0].can_send);
        m.details.facts.entry("C1".into()).or_default().archived = true;
        let row = &m.draft_rows(0, chrono_tz::UTC)[0];
        assert_eq!((row.can_send, row.channel.as_deref()), (false, Some("C1")));
        assert_ne!(m.drafts_key(), before, "the view builds again");
    }

    #[test]
    fn a_thread_of_a_channel_you_are_not_in_cannot_be_opened() {
        let mut m = Model::default();
        m.channels.load_mut(false).list = Some(vec![slack_api::ChannelInfo {
            id: "C7".into(),
            name: "design".into(),
            is_private: false,
            is_archived: false,
            is_member: false,
            num_members: None,
            topic: None,
            purpose: None,
            created: None,
        }]);
        m.load_drafts(vec![
            ("C7:1.000100".into(), "reply".into(), 2),
            ("C7".into(), "words".into(), 1),
        ]);
        let rows = m.draft_rows(0, chrono_tz::UTC);
        let got: Vec<_> = rows
            .iter()
            .map(|r| (r.channel.as_deref(), r.can_send, r.note.as_deref()))
            .collect();
        assert_eq!(
            got,
            [
                (None, false, Some("Join #design to open this thread.")),
                (Some("C7"), false, None),
            ]
        );
    }

    #[test]
    fn an_edit_the_tab_draws_the_same_publishes_nothing() {
        let mut m = Model {
            convs: vec![channel("C1"), channel("C2")],
            ..Model::default()
        };
        let long = "x".repeat(400);
        m.load_drafts(vec![
            ("C1".into(), long.clone(), 1),
            ("C2".into(), "other".into(), 0),
        ]);
        m.views.shown = Some(ViewKind::Drafts(DraftsTab::Drafts));
        // The start of a minute.
        let at = 1_800_000_000_000;
        let mut edit = |key: &str, text: &str, now: i64| {
            let publish = m.set_draft_at(key, text, now);
            m.view(chrono_tz::UTC);
            publish
        };
        assert!(edit("C1", &format!("{long}a"), at), "a new time");
        assert!(
            !edit("C1", &format!("{long}ab"), at + 1_000),
            "past the line"
        );
        assert!(edit("C1", "short", at + 2_000), "another line");
        assert!(!edit("C1", "short ", at + 3_000), "a trailing space");
        assert!(edit("C1", "short  ", at + 60_000), "the next minute");
        assert!(edit("C2", "other ", at + 61_000), "it moves up");
    }

    #[test]
    fn an_edit_past_the_line_of_a_draft_shown_whole_is_published() {
        // No conversation to send to: the row shows all of the text.
        let mut m = Model::default();
        let long = "x".repeat(400);
        m.load_drafts(vec![("C1".into(), long.clone(), 1)]);
        m.views.shown = Some(ViewKind::Drafts(DraftsTab::Drafts));
        let at = 1_800_000_000_000;
        m.set_draft_at("C1", &format!("{long}a"), at);
        m.view(chrono_tz::UTC);
        assert!(m.set_draft_at("C1", &format!("{long}ab"), at + 1_000));
    }
}
