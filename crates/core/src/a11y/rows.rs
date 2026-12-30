//! The sentence of a row in the side views and the views of the message pane: everything the row
//! shows, so its texts need not be read one by one. Built for drawn rows only.

use super::{Reading, picture_name, plural, read_text, spoken_emoji};
use crate::activity::{ActivityItem, ActivityKind};
use crate::channels::{BrowserRow, PersonRow};
use crate::drafts_view::DraftRow;
use crate::files::FileItem;
use crate::mrkdwn::Span;
use crate::people_view::{GroupRow, PersonHit};
use crate::saved::SavedItem;
use crate::scheduled::ScheduledRow;
use crate::search_menu::MenuRow;
use crate::search_state::rows::SearchRow;
use crate::search_tabs::TabState;
use crate::view::ChannelKind;
use crate::views::{DmRow, ThreadItem, UnreadGroup};
use slack_api::Presence;

/// Characters of its first message that a thread's card is named by.
const THREAD_START_CHARS: usize = 40;

/// The parts that are not empty, ", " between; a part's own last full stop goes.
fn sentence<S: AsRef<str>>(parts: impl IntoIterator<Item = S>) -> String {
    let mut out = String::new();
    for part in parts {
        let part = part.as_ref().trim_end_matches('.');
        if part.is_empty() {
            continue;
        }
        if !out.is_empty() {
            out.push_str(", ");
        }
        out.push_str(part);
    }
    out
}

/// The words of `spans`, saying so when there is more.
fn words<'a>(spans: impl IntoIterator<Item = &'a Span>) -> String {
    let (text, cut) = read_text(spans);
    continued(text, cut)
}

fn continued(text: String, cut: bool) -> String {
    if cut {
        format!("{}… message continues", text.trim_end())
    } else {
        text
    }
}

/// Whether `spans` hold something to press (a link or a mention), whose text must stay in the
/// tree.
pub fn has_links<'a>(spans: impl IntoIterator<Item = &'a Span>) -> bool {
    spans.into_iter().any(|s| {
        matches!(
            s,
            Span::Link { .. }
                | Span::UserMention { .. }
                | Span::ChannelMention { .. }
                | Span::GroupMention { .. }
        )
    })
}

pub(crate) fn presence(p: Option<Presence>) -> &'static str {
    match p {
        Some(Presence::Active) => "active",
        Some(Presence::Away) => "away",
        None => "",
    }
}

pub(crate) fn status(c: Option<&crate::StatusChip>) -> String {
    match c {
        Some(c) if c.label.is_empty() => format!("status: {}", spoken_emoji(&c.emoji.name)),
        Some(c) => format!("status: {}", c.label),
        None => String::new(),
    }
}

fn counted(n: u32, one: &str, many: &str) -> String {
    if n == 0 {
        String::new()
    } else {
        plural(n, one, many)
    }
}

fn flag(on: bool, word: &'static str) -> &'static str {
    if on { word } else { "" }
}

impl DmRow {
    /// "Ana, active, status: Lunch, unread, 2 mentions, You: see you, Yesterday".
    pub fn a11y_label(&self) -> String {
        let people = match self.kind {
            ChannelKind::Mpim => counted(self.member_count, "person", "people"),
            _ => String::new(),
        };
        sentence([
            self.name.as_str(),
            &people,
            presence(self.presence),
            &status(self.status.as_ref()),
            flag(self.unread, "unread"),
            &counted(self.mentions, "mention", "mentions"),
            &self.preview,
            &self.time_label,
        ])
    }
}

impl ActivityItem {
    /// "Ana mentioned you in #dev, unread, the message, Dec 14th at 16:28".
    pub fn a11y_label(&self) -> String {
        let h = self.headline();
        let reaction = match (&self.reaction, self.kind) {
            (Some(name), ActivityKind::Reaction) => spoken_emoji(name),
            _ => String::new(),
        };
        let parts = [&h.name, &h.before, &reaction, &h.after];
        let head: Vec<&str> = (parts.into_iter())
            .map(String::as_str)
            .filter(|p| !p.is_empty())
            .collect();
        sentence([
            head.join(" ").as_str(),
            flag(self.unread, "unread"),
            &self.preview,
            &self.time_label,
        ])
    }
}

impl SavedItem {
    /// "#dev, Overdue by 2 hours, Ana, the message".
    pub fn a11y_label(&self) -> String {
        sentence([
            self.title.as_str(),
            self.due_label.as_deref().unwrap_or_default(),
            flag(self.completed, "completed"),
            self.author(),
            &self.preview,
        ])
    }
}

impl UnreadGroup {
    /// The group's button, which says alone which conversation it reads: "Mark as read, #dev".
    pub fn mark_read_label(&self) -> String {
        format!("Mark as read, {}", self.title)
    }

    /// The header of an Unreads group: "#dev, 2 mentions, showing the first 20 unread".
    pub fn a11y_label(&self) -> String {
        sentence([
            self.title.as_str(),
            &counted(self.mentions, "mention", "mentions"),
            flag(self.more, "showing the first 20 unread"),
        ])
    }
}

impl ThreadItem {
    /// "Thread in #dev, Ana: Release?, 2 unread replies": who started it and how, which tells
    /// the threads of one channel apart. Its rows say their messages themselves.
    pub fn a11y_label(&self, recording: bool) -> String {
        let start = self.rows.first().map(|root| {
            let (text, cut) = read_text(&root.spans);
            let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
            let short: String = text.chars().take(THREAD_START_CHARS).collect();
            let cut = cut || short.len() < text.len();
            match short.trim_end() {
                "" => root.author.clone(),
                short if cut => format!("{}: {short}…", root.author),
                short => format!("{}: {short}", root.author),
            }
        });
        sentence([
            format!("Thread in {}", self.title).as_str(),
            start.as_deref().unwrap_or_default(),
            &counted(self.unread, "unread reply", "unread replies"),
            flag(recording, "unsent recording"),
        ])
    }
}

/// A button of a message that was not sent: "Retry message to thread in #general". `place` is
/// a draft row's title, or the conversation's.
pub fn failed_action_label(verb: &str, place: &str) -> String {
    format!("{verb} message to {}", draft_place(place))
}

/// A draft's title inside a sentence.
fn draft_place(title: &str) -> String {
    for lead in ["Thread ", "Unknown "] {
        if let Some(rest) = title.strip_prefix(lead) {
            return format!("{}{rest}", lead.to_lowercase());
        }
    }
    title.to_string()
}

impl DraftRow {
    /// "#general, 12:03, the text, 1 file"; a failed message says "not sent" after its place.
    pub fn a11y_label(&self) -> String {
        let full = self.full.as_deref().map(|full| {
            let mut read = Reading::default();
            read.push(full);
            continued(read.text, read.cut)
        });
        sentence([
            self.title.as_str(),
            flag(self.failed.is_some(), "not sent"),
            flag(self.saved.is_some(), "saved draft"),
            &self.time,
            full.as_deref().unwrap_or(&self.text),
            self.recording.as_ref().map_or("", |r| r.label.as_str()),
            &self.files_label().unwrap_or_default(),
            self.note.as_deref().unwrap_or_default(),
        ])
    }

    /// The name of a row's button: "Delete draft to #general". A failed message is no draft.
    pub fn action_label(&self, verb: &str) -> String {
        match self.failed {
            Some(_) => failed_action_label(verb, &self.title),
            None if self.saved.is_some() => {
                format!("{verb} saved draft to {}", draft_place(&self.title))
            }
            None => format!("{verb} draft to {}", draft_place(&self.title)),
        }
    }
}

impl ScheduledRow {
    /// "Scheduled message in #general, for tomorrow at 9:00, the text".
    pub fn a11y_label(&self) -> String {
        sentence([
            format!("Scheduled message {}", self.destination).as_str(),
            &format!("for {}", self.when_label),
            &words(&self.spans),
        ])
    }

    /// The name of a row's button: "Delete scheduled message in #general".
    pub fn action_label(&self, verb: &str) -> String {
        format!("{verb} scheduled message {}", self.destination)
    }
}

impl SearchRow {
    /// A row of the Sent tab or of the search results: "#general, Dec 14th at 16:28, Ana, the text".
    pub fn a11y_label(&self) -> String {
        let said = words(self.spans.iter().map(|s| &s.span));
        // A `/me` message is one sentence with its sender.
        let (author, said) = match self.me {
            true => ("", format!("{} {said}", self.author)),
            false => (self.author.as_str(), said),
        };
        sentence([
            self.channel_label.as_str(),
            &self.stamp_label,
            author,
            &said,
        ])
    }
}

impl FileItem {
    /// "plan.pdf, PDF, 1 MB, Ana, #dev, Dec 14th at 16:28, Downloaded". `place`: the row says
    /// where the file was shared; `state`: how its download goes, if at all.
    pub fn a11y_label(&self, place: bool, state: &str) -> String {
        sentence([
            picture_name(self.alt.as_deref(), Some(&self.name)).as_str(),
            &self.kind_label,
            &self.size_label,
            &self.sharer,
            if place { &self.title } else { "" },
            &self.date_label,
            state,
        ])
    }
}

impl BrowserRow {
    /// [`BrowserRow::spoken`], then the members and topic the row also shows.
    pub fn a11y_label(&self) -> String {
        sentence([&self.spoken(), &self.members, &self.topic])
    }
}

impl PersonHit {
    /// "ada, active, status: Lunch, Ada Lovelace, Engineer".
    pub fn a11y_label(&self) -> String {
        let p = &self.person;
        sentence([
            p.name.as_str(),
            presence(p.presence),
            &status(p.status.as_ref()),
            &p.second_name,
            &self.title,
        ])
    }
}

impl GroupRow {
    pub fn a11y_label(&self) -> String {
        sentence([&self.name, &self.handle, &self.about])
    }
}

impl TabState {
    /// A search tab with its count: "Messages, 1,469".
    pub fn a11y_label(&self, name: &str) -> String {
        sentence([name, &self.total_label().unwrap_or_default()])
    }
}

impl MenuRow {
    /// "from:@ada, Ada Lovelace".
    pub fn a11y_label(&self) -> String {
        sentence([&format!("{}{}", self.pre, self.label), &self.tail])
    }
}

impl PersonRow {
    /// "radia, Radia Perlman".
    pub fn a11y_label(&self) -> String {
        sentence([self.name.as_str(), &self.second_name])
    }
}

#[cfg(test)]
mod tests;
