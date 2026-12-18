//! Rows ready to draw.

use crate::mrkdwn::{NameLookup, Span, parse_mrkdwn};
use chrono::{DateTime, TimeZone};
use slack_store::{ConversationKind, ConversationRecord, MessageRecord};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChannelKind {
    Channel,
    PrivateChannel,
    Im,
    Mpim,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ChannelRow {
    pub id: String,
    pub name: String,
    pub kind: ChannelKind,
    pub unread: bool,
    pub mentions: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SidebarSection {
    pub title: String,
    pub rows: Vec<ChannelRow>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MessageRow {
    pub ts: String,
    pub author: String,
    pub time_label: String,
    pub day_separator: Option<String>,
    pub show_header: bool,
    pub spans: Vec<Span>,
    pub edited: bool,
    pub reply_count: u32,
}

/// Mention badge text: the count, "99+" above 99.
pub fn badge_text(mentions: u32) -> String {
    if mentions > 99 {
        "99+".into()
    } else {
        mentions.to_string()
    }
}

/// "1 reply" or "N replies".
pub fn reply_label(count: u32) -> String {
    if count == 1 {
        "1 reply".into()
    } else {
        format!("{count} replies")
    }
}

/// The avatar placeholder letter: the first letter or digit of `name`, upper case ("?" if none).
pub fn initial(name: &str) -> String {
    name.chars()
        .find(|c| c.is_alphanumeric())
        .map_or_else(|| "?".into(), |c| c.to_uppercase().collect())
}

const GROUP_SECS: i64 = 5 * 60;

fn ts_secs(ts: &str) -> i64 {
    ts.split('.')
        .next()
        .and_then(|s| s.parse().ok())
        .unwrap_or(0)
}

/// Rows for messages in chronological order.
pub fn message_rows(
    msgs: &[MessageRecord],
    names: &impl NameLookup,
    tz: chrono_tz::Tz,
) -> Vec<MessageRow> {
    let mut rows = Vec::with_capacity(msgs.len());
    let mut prev: Option<(&MessageRecord, i64, chrono::NaiveDate)> = None;
    for m in msgs {
        let secs = ts_secs(&m.ts);
        let local: DateTime<chrono_tz::Tz> = tz
            .timestamp_opt(secs, 0)
            .single()
            .unwrap_or_else(|| tz.timestamp_opt(0, 0).unwrap());
        let date = local.date_naive();
        let new_day = prev.is_none_or(|(_, _, d)| d != date);
        let same_author = prev.is_some_and(|(p, psecs, _)| {
            m.user.is_some() && p.user == m.user && secs - psecs <= GROUP_SECS
        });
        let author = match &m.user {
            Some(id) => names.user(id).unwrap_or_else(|| id.clone()),
            None => m
                .author_name
                .clone()
                .unwrap_or_else(|| "unknown".to_string()),
        };
        rows.push(MessageRow {
            ts: m.ts.clone(),
            author,
            time_label: local.format("%H:%M").to_string(),
            day_separator: new_day.then(|| local.format("%A, %B %-d, %Y").to_string()),
            show_header: new_day || !same_author,
            spans: parse_mrkdwn(&m.text, names),
            edited: m.edited,
            reply_count: m.reply_count,
        });
        prev = Some((m, secs, date));
    }
    rows
}

fn ts_key(ts: &Option<String>) -> (i64, i64) {
    let Some(ts) = ts else { return (-1, 0) };
    let (a, b) = ts.split_once('.').unwrap_or((ts, "0"));
    (a.parse().unwrap_or(0), b.parse().unwrap_or(0))
}

/// "Channels" (alphabetical), then "Direct messages" (most recent first). Empty sections are omitted.
pub fn sidebar(convs: &[ConversationRecord], names: &impl NameLookup) -> Vec<SidebarSection> {
    let row = |c: &ConversationRecord, name: String, kind| ChannelRow {
        id: c.id.clone(),
        name,
        kind,
        unread: c.unread,
        mentions: c.mentions,
    };
    let mut channels: Vec<_> = convs
        .iter()
        .filter(|c| c.kind == ConversationKind::Channel)
        .collect();
    channels.sort_by_key(|c| c.name.to_lowercase());
    let mut dms: Vec<_> = convs
        .iter()
        .filter(|c| c.kind != ConversationKind::Channel)
        .collect();
    dms.sort_by_key(|c| std::cmp::Reverse(ts_key(&c.latest_ts)));

    let mut sections = Vec::new();
    let rows: Vec<_> = channels
        .into_iter()
        .map(|c| {
            let kind = if c.is_private {
                ChannelKind::PrivateChannel
            } else {
                ChannelKind::Channel
            };
            row(c, c.name.clone(), kind)
        })
        .collect();
    if !rows.is_empty() {
        sections.push(SidebarSection {
            title: "Channels".into(),
            rows,
        });
    }
    let rows: Vec<_> = dms
        .into_iter()
        .map(|c| match c.kind {
            ConversationKind::Im => {
                let name = match &c.dm_peer {
                    Some(p) => names.user(p).unwrap_or_else(|| p.clone()),
                    None => c.name.clone(),
                };
                row(c, name, ChannelKind::Im)
            }
            _ => {
                let name = if c.mpim_members.is_empty() {
                    c.name.clone()
                } else {
                    let ms: Vec<_> = c
                        .mpim_members
                        .iter()
                        .map(|m| names.user(m).unwrap_or_else(|| m.clone()))
                        .collect();
                    ms.join(", ")
                };
                row(c, name, ChannelKind::Mpim)
            }
        })
        .collect();
    if !rows.is_empty() {
        sections.push(SidebarSection {
            title: "Direct messages".into(),
            rows,
        });
    }
    sections
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn badge_text_caps_at_99() {
        assert_eq!(badge_text(3), "3");
        assert_eq!(badge_text(99), "99");
        assert_eq!(badge_text(100), "99+");
    }

    #[test]
    fn reply_label_pluralises() {
        assert_eq!(reply_label(1), "1 reply");
        assert_eq!(reply_label(4), "4 replies");
    }

    #[test]
    fn initial_is_first_letter_upper() {
        assert_eq!(initial("ada"), "A");
        assert_eq!(initial("  \u{e9}mile"), "\u{c9}");
        assert_eq!(initial("@@"), "?");
        assert_eq!(initial(""), "?");
    }
}
