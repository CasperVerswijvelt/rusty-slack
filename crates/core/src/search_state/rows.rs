//! The open search's result rows ready to draw.

use super::SearchState;
use super::left_out::{Excluded, Hidden, LeftOut, hides_file};
use crate::channels::{
    BrowseChoices, BrowserRow, Channels, browser_rows, joined_names, person_row,
};
use crate::day_chip::long_date;
use crate::display::HourClock;
use crate::files::{Entry, file_items};
use crate::hidden_files::HiddenFiles;
use crate::media::MediaKey;
use crate::model::{Names, Users};
use crate::mrkdwn::{NameLookup, Span, parse_mrkdwn};
use crate::said::{UNKNOWN_CONVERSATION, UNKNOWN_USER};
use crate::search_filters::{Known, chips};
use crate::search_tabs::{SearchStatus, SearchTabs, SearchView, TabView};
use crate::status::StatusChip;
use crate::view::{conversation_name, ts_num};
use chrono::{Datelike, TimeZone, Timelike};
use slack_api::{ChannelInfo, Presence, SearchMatch};
use slack_store::{ConversationKind, ConversationRecord, UserRecord};
use std::collections::{HashMap, HashSet};
use std::ops::Range;

/// The ending of the day `d` of a month: "st", "nd", "rd" or "th".
pub(crate) fn ordinal(d: u32) -> &'static str {
    match (d % 10, d / 10) {
        (_, 1) => "th",
        (1, _) => "st",
        (2, _) => "nd",
        (3, _) => "rd",
        _ => "th",
    }
}

/// "Dec 14th": the day with its ordinal. With `current_year`, the year follows ("Dec 14th,
/// 2024") when `t` is in another one.
pub(crate) fn day_label<Tz: TimeZone>(t: &chrono::DateTime<Tz>, current_year: Option<i32>) -> String
where
    Tz::Offset: std::fmt::Display,
{
    let d = t.day();
    let base = format!("{} {d}{}", t.format("%b"), ordinal(d));
    match current_year {
        Some(y) if y != t.year() => format!("{base}, {}", t.year()),
        _ => base,
    }
}

/// "Dec 14th at 16:28": the day with its ordinal, then the time as messages write it.
pub(crate) fn stamp<Tz: TimeZone>(t: &chrono::DateTime<Tz>, clock: HourClock) -> String
where
    Tz::Offset: std::fmt::Display,
{
    let time = clock.padded(t.hour(), t.minute());
    format!("{} at {time}", day_label(t, None))
}

/// "Monday, 14 December 2026 at 16:28:05": the tooltip of a time.
pub(crate) fn full_stamp<Tz: TimeZone>(t: &chrono::DateTime<Tz>, clock: HourClock) -> String
where
    Tz::Offset: std::fmt::Display,
{
    let time = clock.with_seconds(t.hour(), t.minute(), t.second());
    let day = t.date_naive();
    format!("{} {} at {time}", long_date(day), day.year())
}

/// One result.
#[derive(Debug, Clone, PartialEq)]
pub struct SearchRow {
    pub channel_id: String,
    /// "#name" for a channel, the person for a DM, the people for a group DM.
    pub channel_label: String,
    pub author: String,
    /// The author's status emoji.
    pub author_status: Option<StatusChip>,
    pub avatar: Option<MediaKey>,
    pub ts: String,
    /// The thread of a reply; `None` for any other message.
    pub thread_ts: Option<String>,
    /// "Dec 14th at 16:28".
    pub stamp_label: String,
    /// [`full_stamp`], the tooltip of `stamp_label`.
    pub full_time: String,
    /// A `/me` message, as on [`crate::MessageRow::me`].
    pub me: bool,
    pub spans: Vec<SearchSpan>,
}

/// A span of a result's text and the byte ranges of its shown text that matched the query.
/// Only text, link and code block spans carry ranges.
#[derive(Debug, Clone, PartialEq)]
pub struct SearchSpan {
    pub span: Span,
    pub highlights: Vec<Range<usize>>,
}

/// What the rows of the tabs are built from.
pub(crate) struct Parts<'a> {
    pub names: &'a Names<'a>,
    pub convs: &'a [ConversationRecord],
    pub users: &'a Users,
    pub presence: &'a HashMap<String, Presence>,
    pub channels: &'a Channels,
    /// Generations: channel names (also bumped by a join or leave), emoji, presence.
    pub channel_names: u64,
    pub emoji: u64,
    pub presence_gen: u64,
    pub display_gen: u64,
    /// [`crate::model::Model::status_key`]: changes when a status ends.
    pub status: (u64, i64),
    pub hidden_files: &'a HiddenFiles,
    pub excluded: &'a Excluded,
    pub me: Option<&'a str>,
    pub tz: chrono_tz::Tz,
}

impl SearchState {
    /// The view; each tab's rows build again only when what they show changed.
    pub fn view(&mut self, p: &Parts) -> SearchView {
        let users = p.users.generation;
        let me = || p.me.map(Into::into);
        let out = p.excluded.hidden_for(&self.query, |id| {
            let joined = p.convs.iter().find(|c| c.id == id);
            joined
                .map(|c| c.name.clone())
                .or_else(|| p.names.channel(id))
        });
        let shown = self.show_left_out;
        let left = (p.excluded.generation, shown);
        let message_out = |m: &SearchMatch| out.contains(m.channel_id.as_str());
        let file_out = |e: &Entry| hides_file(&out, e) && !p.hidden_files.hides(&e.file.id);
        let left_out = LeftOut {
            messages: hidden(&self.messages.data, self.messages.added, shown, message_out),
            files: hidden(&self.files.data, self.files.added, shown, file_out),
            shown,
            unplaced: !out.is_empty()
                && !shown
                && self
                    .files
                    .data
                    .iter()
                    .any(|e| e.places.is_empty() && !p.hidden_files.hides(&e.file.id)),
            revision: p.excluded.generation,
        };
        let messages = self.messages.rows(
            (
                users,
                p.channel_names,
                p.emoji,
                me(),
                p.display_gen,
                p.status,
                left,
            ),
            |d| {
                d.iter()
                    .filter(|m| shown || !message_out(m))
                    .map(|m| row(m, p.names, p.convs, p.tz))
                    .collect()
            },
        );
        let files = self.files.rows(
            (
                users,
                p.channel_names,
                p.emoji,
                me(),
                p.display_gen,
                (p.hidden_files.generation, 0),
                left,
            ),
            |d| {
                let listed = d.iter().filter(|e| shown || !file_out(e));
                file_items(listed, p.hidden_files, p.names, p.convs, p.tz)
            },
        );
        let key = (
            users,
            p.presence_gen,
            p.emoji,
            None,
            p.display_gen,
            p.status,
            (0, false),
        );
        let people = self.people.rows(key, |d| {
            let row = |u: &UserRecord| {
                // The loaded user is the newest.
                let u = p.users.get(&u.id).unwrap_or(u);
                let presence = p.presence.get(&u.id).copied();
                person_row(u, presence, p.names.form(), p.names.status_of(u))
            };
            d.iter().map(row).collect()
        });
        let opened = self.channels.state.status == SearchStatus::Loading;
        let words = &self.words;
        let only_mine = self.only_mine;
        let channels = self.channels.rows(
            (
                p.channels.generation(),
                p.channel_names,
                u64::from(opened) | u64::from(only_mine) << 1,
                None,
                p.display_gen,
                (0, 0),
                (0, false),
            ),
            |_| match opened {
                true => {
                    let mut rows =
                        channel_rows(p.channels.list().unwrap_or_default(), p.convs, words);
                    rows.retain(|r| r.joined || !only_mine);
                    rows
                }
                false => Vec::new(),
            },
        );
        let known = Known {
            users: p.users,
            convs: p.convs,
            form: p.names.form(),
            me: p.me,
            cached: p.channels.known.as_ref().map_or(&[][..], |k| &k.1[..]),
            pins: Some(&self.pins),
        };
        let today = crate::day_chip::today_in(p.tz);
        SearchView {
            left_out,
            chips: chips(&self.query, self.tab, only_mine, &known, today),
            people_options: self.people_options.clone(),
            query: self.query.clone(),
            tab: self.tab,
            sort: self.sort,
            tabs: SearchTabs {
                messages: TabView {
                    state: self.messages.state.clone(),
                    rows: messages,
                },
                files: TabView {
                    state: self.files.state.clone(),
                    rows: files,
                },
                channels: TabView {
                    state: self.channel_state(p.channels, channels.len()),
                    rows: channels,
                },
                people: TabView {
                    state: self.people.state.clone(),
                    rows: people,
                },
            },
        }
    }
}

/// What a tab has of left out channels; `added` is where its last page's results begin.
fn hidden<D>(data: &[D], added: usize, shown: bool, out: impl Fn(&D) -> bool) -> Hidden {
    let count = data.iter().filter(|d| out(d)).count() as u32;
    let last = &data[added.min(data.len())..];
    Hidden {
        count,
        stalled: !shown && count > 0 && last.iter().all(out),
    }
}

/// The channels matching `words` as the channel browser lists them: the team's public ones and
/// those of the sidebar, private ones included. A private one of `list` that left the sidebar
/// since the list loaded is not listed.
fn channel_rows(
    list: &[ChannelInfo],
    convs: &[ConversationRecord],
    words: &str,
) -> Vec<BrowserRow> {
    let mine = convs.iter().filter(|c| c.kind == ConversationKind::Channel);
    let public = list.iter().filter(|c| !c.is_private && !c.is_archived);
    let listed: HashSet<&str> = public.clone().map(|c| c.id.as_str()).collect();
    let cached: Vec<ChannelInfo> = mine
        .filter(|c| !listed.contains(c.id.as_str()))
        .map(|c| ChannelInfo {
            id: c.id.clone(),
            name: c.name.clone(),
            is_private: c.is_private,
            is_archived: false,
            is_member: true,
            num_members: None,
            topic: None,
            purpose: None,
            created: None,
        })
        .collect();
    let all = public.chain(&cached);
    browser_rows(all, words, &joined_names(convs), BrowseChoices::default())
}

pub(crate) fn row(
    m: &SearchMatch,
    names: &impl NameLookup,
    convs: &[ConversationRecord],
    tz: chrono_tz::Tz,
) -> SearchRow {
    let secs = ts_num(&m.ts).0;
    let local = tz
        .timestamp_opt(secs, 0)
        .single()
        .unwrap_or_else(|| tz.timestamp_opt(0, 0).unwrap());
    let author = (m.user.as_deref().and_then(|id| names.user(id)))
        .or_else(|| m.username.clone())
        .unwrap_or_else(|| UNKNOWN_USER.into());
    let mut spans = spans(&m.text, names);
    if m.me {
        for s in &mut spans {
            crate::said::slant(std::slice::from_mut(&mut s.span));
        }
    }
    SearchRow {
        channel_id: m.channel_id.clone(),
        channel_label: channel_label(m, names, convs),
        author,
        author_status: m.user.as_deref().and_then(|u| names.status(u)),
        avatar: m
            .user
            .as_deref()
            .and_then(|u| names.avatar(u))
            .map(MediaKey),
        ts: m.ts.clone(),
        thread_ts: m.thread_ts.clone().filter(|t| *t != m.ts),
        stamp_label: stamp(&local, names.clock()),
        full_time: full_stamp(&local, names.clock()),
        me: m.me,
        spans,
    }
}

/// As the sidebar names the conversation, `#` before a channel. A conversation not in the
/// sidebar is named from the match: a DM's name is its person's id, a group DM's lists handles.
fn channel_label(m: &SearchMatch, names: &impl NameLookup, convs: &[ConversationRecord]) -> String {
    if let Some(c) = convs.iter().find(|c| c.id == m.channel_id) {
        let name = conversation_name(c, names);
        return match c.kind {
            ConversationKind::Channel => format!("#{name}"),
            _ => name,
        };
    }
    if m.is_im {
        // Its name is an id.
        let peer = m.channel_name.as_deref();
        return peer.map_or_else(|| UNKNOWN_USER.into(), |id| names.user_or_unknown(id));
    }
    let Some(name) = m.channel_name.clone() else {
        return UNKNOWN_CONVERSATION.into();
    };
    if m.is_mpim {
        mpdm_handles(&name)
    } else {
        format!("#{name}")
    }
}

/// `mpdm-ann--bob--cy-1` to "ann, bob, cy".
pub(crate) fn mpdm_handles(name: &str) -> String {
    let Some(inner) = name.strip_prefix("mpdm-") else {
        return name.to_string();
    };
    let inner = match inner.rsplit_once('-') {
        Some((head, n)) if !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) => head,
        _ => inner,
    };
    inner.split("--").collect::<Vec<_>>().join(", ")
}

/// The shown text of a span that can carry highlights.
fn shown(s: &Span) -> &str {
    match s {
        Span::Text { text, .. } | Span::Link { text, .. } | Span::CodeBlock(text) => text,
        _ => "",
    }
}

/// `raw` without highlight markers, parsed, each span with the highlights in its shown text.
/// A highlighted word is found in the shown text of all spans in order, after the one before
/// it; a word only inside markup (such as a link's address) highlights nothing.
pub(crate) fn spans(raw: &str, names: &impl NameLookup) -> Vec<SearchSpan> {
    let (text, ranges) = crate::search::highlight(raw);
    let spans = parse_mrkdwn(&text, names);
    let plain: String = spans.iter().map(shown).collect();
    let mut found = Vec::new();
    let mut at = 0;
    for r in ranges {
        let word = &text[r];
        if let Some(i) = plain[at..].find(word) {
            found.push(at + i..at + i + word.len());
            at += i + word.len();
        }
    }
    let mut start = 0;
    spans
        .into_iter()
        .map(|span| {
            let end = start + shown(&span).len();
            let highlights = found
                .iter()
                .filter(|r| r.start < end && r.end > start)
                .map(|r| r.start.max(start) - start..r.end.min(end) - start)
                .collect();
            start = end;
            SearchSpan { span, highlights }
        })
        .collect()
}
