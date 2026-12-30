//! "Clean up your channel list": which channels the dialog lists, what each row says, which are
//! picked and what a confirm sends.
//!
//! Slack does not tell when you last viewed a channel. What is known is the newest message you
//! read (`last_read`) and when you opened it on this computer.

use crate::sync::{CleanupCommand, Command};
use chrono::{DateTime, Days, Months, NaiveDate, Utc};
use chrono_tz::Tz;
use slack_store::{ConversationKind, ConversationRecord};
use std::collections::{HashMap, HashSet};

/// Names a confirm spells out before "and N more".
const NAMED: usize = 8;

/// How long a channel has gone without you, to be listed.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum CleanupAge {
    Days30,
    Days60,
    #[default]
    Months3,
    Months6,
    Year,
}

impl CleanupAge {
    pub const ALL: [CleanupAge; 5] = [
        CleanupAge::Days30,
        CleanupAge::Days60,
        CleanupAge::Months3,
        CleanupAge::Months6,
        CleanupAge::Year,
    ];

    pub fn label(self) -> &'static str {
        match self {
            CleanupAge::Days30 => "30 days",
            CleanupAge::Days60 => "60 days",
            CleanupAge::Months3 => "3 months",
            CleanupAge::Months6 => "6 months",
            CleanupAge::Year => "1 year",
        }
    }

    /// The instant this long before `now`.
    fn before(self, now: DateTime<Utc>) -> Option<DateTime<Utc>> {
        match self {
            CleanupAge::Days30 => now.checked_sub_days(Days::new(30)),
            CleanupAge::Days60 => now.checked_sub_days(Days::new(60)),
            CleanupAge::Months3 => now.checked_sub_months(Months::new(3)),
            CleanupAge::Months6 => now.checked_sub_months(Months::new(6)),
            CleanupAge::Year => now.checked_sub_months(Months::new(12)),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CleanupAction {
    Leave,
    Mute,
}

#[derive(Debug, Clone, PartialEq)]
struct Channel {
    id: String,
    name: String,
    private: bool,
    muted: bool,
    /// Seconds of the newest message read; `Some(0)` is nothing read, `None` not known.
    read: Option<i64>,
    latest: Option<i64>,
    unread: bool,
    mentions: u32,
    /// Seconds.
    opened: Option<i64>,
}

/// What the open dialog is made of.
#[derive(Debug, Clone, PartialEq)]
pub struct CleanupData {
    /// The workspace these are of: a confirm carries it.
    pub team: String,
    channels: Vec<Channel>,
    now: i64,
    tz: Tz,
}

/// A listed channel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CleanupRow {
    pub id: String,
    pub name: String,
    pub private: bool,
    pub muted: bool,
    /// What is known about it, ready to draw.
    pub detail: String,
    /// Slack gives no read date for it: listed last, under a heading of its own.
    pub unknown: bool,
}

fn secs(ts: &str) -> Option<i64> {
    ts.split('.').next()?.parse().ok()
}

impl CleanupData {
    /// The member channels among `convs`, without DMs, group messages and #general.
    /// `opened_at` is in milliseconds.
    pub(crate) fn new(
        team: String,
        convs: &[ConversationRecord],
        general: Option<&str>,
        muted: impl Fn(&str) -> bool,
        opened_at: &HashMap<String, i64>,
        now: i64,
        tz: Tz,
    ) -> CleanupData {
        let channels = convs
            .iter()
            .filter(|c| c.kind == ConversationKind::Channel)
            .filter(|c| !crate::view::is_general(general, &c.id, &c.name))
            .map(|c| Channel {
                id: c.id.clone(),
                name: c.name.clone(),
                private: c.is_private,
                muted: muted(&c.id),
                read: c.last_read.as_deref().and_then(secs),
                latest: c.latest_ts.as_deref().and_then(secs),
                unread: c.unread,
                mentions: c.mentions,
                opened: opened_at.get(&c.id).map(|ms| ms.div_euclid(1000)),
            })
            .collect();
        CleanupData {
            team,
            channels,
            now,
            tz,
        }
    }

    /// The channels whose last known activity of yours is older than `age`: those with a read
    /// date oldest first, then by name those without one.
    pub fn rows(&self, age: CleanupAge) -> Vec<CleanupRow> {
        let Some(cutoff) = DateTime::from_timestamp(self.now, 0).and_then(|n| age.before(n)) else {
            return Vec::new();
        };
        let cutoff = cutoff.timestamp();
        let mut listed: Vec<(bool, i64, &Channel)> = self
            .channels
            .iter()
            .filter_map(|c| {
                let read = c.read.filter(|&r| r > 0);
                let known = read.into_iter().chain(c.opened).max();
                if known.is_some_and(|k| k >= cutoff) {
                    return None;
                }
                let at = read.and(known).unwrap_or_default();
                Some((read.is_none(), at, c))
            })
            .collect();
        listed.sort_by(|a, b| (a.0, a.1, &a.2.name).cmp(&(b.0, b.1, &b.2.name)));
        listed
            .into_iter()
            .map(|(unknown, _, c)| CleanupRow {
                id: c.id.clone(),
                name: c.name.clone(),
                private: c.private,
                muted: c.muted,
                detail: self.detail(c),
                unknown,
            })
            .collect()
    }

    fn day(&self, at: i64) -> Option<NaiveDate> {
        Some(crate::day_chip::day_in(
            DateTime::from_timestamp(at, 0)?,
            self.tz,
        ))
    }

    fn detail(&self, c: &Channel) -> String {
        let date = |d: NaiveDate| d.format("%-d %B %Y").to_string();
        let read = c.read.filter(|&r| r > 0);
        let read_day = read.and_then(|r| self.day(r));
        let mut parts = vec![match read_day {
            Some(d) => format!("Newest message you read: {}", date(d)),
            None if c.read == Some(0) => "No message read".to_string(),
            None => "No read date".to_string(),
        }];
        if let Some(d) = c.opened.and_then(|o| self.day(o))
            && read_day.is_none_or(|r| d > r)
        {
            parts.push(format!("Opened here {}", date(d)));
        }
        let since = if read.is_some() { " since" } else { "" };
        if c.mentions > 0 {
            let s = if c.mentions == 1 { "" } else { "s" };
            parts.push(format!("{} mention{s}{since}", c.mentions));
        } else if c.unread {
            parts.push(format!("Unread messages{since}"));
        } else if let (Some(read), Some(latest)) = (read, c.latest)
            && latest <= read
        {
            parts.push("Nothing new since".to_string());
        }
        if c.muted {
            parts.push("Muted".to_string());
        }
        parts.join(" \u{b7} ")
    }

    /// The question before `action` on the picked ones of `rows`; `None` when it has nothing
    /// to do. A muted channel is not muted again.
    pub fn confirm(
        &self,
        rows: &[CleanupRow],
        picks: &CleanupPicks,
        action: CleanupAction,
    ) -> Option<CleanupConfirm> {
        let chosen: Vec<&CleanupRow> = rows
            .iter()
            .filter(|r| picks.contains(&r.id))
            .filter(|r| action == CleanupAction::Leave || !r.muted)
            .collect();
        let n = chosen.len();
        if n == 0 {
            return None;
        }
        let verb = match action {
            CleanupAction::Leave => "Leave",
            CleanupAction::Mute => "Mute",
        };
        let noun = if n == 1 { "channel" } else { "channels" };
        let private: Vec<&str> = chosen
            .iter()
            .filter(|r| r.private && action == CleanupAction::Leave)
            .map(|r| r.name.as_str())
            .collect();
        Some(CleanupConfirm {
            title: format!("{verb} {n} {noun}?"),
            names: named(&chosen.iter().map(|r| r.name.as_str()).collect::<Vec<_>>()),
            private: (!private.is_empty()).then(|| format!("Private: {}", named(&private))),
            ok: format!("{verb} {noun}"),
            command: Command::Cleanup(CleanupCommand::Apply {
                team: self.team.clone(),
                action,
                channels: chosen.iter().map(|r| r.id.clone()).collect(),
            }),
        })
    }
}

/// "#a, #b and 3 more".
pub(crate) fn named(names: &[&str]) -> String {
    let shown: Vec<String> = names.iter().take(NAMED).map(|n| format!("#{n}")).collect();
    match names.len() - shown.len() {
        0 => match shown.split_last() {
            Some((last, rest)) if !rest.is_empty() => format!("{} and {last}", rest.join(", ")),
            _ => shown.concat(),
        },
        more => format!("{} and {more} more", shown.join(", ")),
    }
}

/// What a confirm says, and what its button sends.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CleanupConfirm {
    pub title: String,
    pub names: String,
    /// Which of them are private, when leaving: the app warns about those.
    pub private: Option<String>,
    pub ok: String,
    pub command: Command,
}

/// The picked channels. Nothing is picked at first.
#[derive(Debug, Clone, Default)]
pub struct CleanupPicks(HashSet<String>);

impl CleanupPicks {
    pub fn toggle(&mut self, id: &str) {
        if !self.0.remove(id) {
            self.0.insert(id.to_owned());
        }
    }

    pub fn contains(&self, id: &str) -> bool {
        self.0.contains(id)
    }

    /// Drops the picks `rows` no longer lists.
    pub fn keep_listed(&mut self, rows: &[CleanupRow]) {
        self.0.retain(|id| rows.iter().any(|r| r.id == *id));
    }

    pub fn count(&self, rows: &[CleanupRow]) -> usize {
        rows.iter().filter(|r| self.contains(&r.id)).count()
    }
}

/// How far a confirmed run got.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CleanupProgress {
    pub action: CleanupAction,
    /// The channels changed, or with their call on its way.
    pub done: usize,
    pub total: usize,
}

impl CleanupProgress {
    fn verb(self) -> &'static str {
        match self.action {
            CleanupAction::Leave => "Leaving",
            CleanupAction::Mute => "Muting",
        }
    }

    /// Why the dialog's buttons are off while it runs.
    pub fn line(self) -> String {
        format!("{} channels, {} of {}", self.verb(), self.done, self.total)
    }

    /// What a run stopped before its end says.
    pub(crate) fn stopped_line(self) -> String {
        format!(
            "Stopped {} channels after {} of {}. The rest was not changed.",
            self.verb().to_lowercase(),
            self.done,
            self.total
        )
    }
}

/// Clean up's own state in the model.
#[derive(Default)]
pub(crate) struct CleanupState {
    /// While the dialog is open: when each conversation remembered was opened, in milliseconds.
    pub opened: Option<HashMap<String, i64>>,
    /// Counts the runs; a [`CleanupCommand::Stop`] moves on.
    pub run: u64,
    pub progress: Option<CleanupProgress>,
    /// The demo's channels for it are there.
    pub seeded: bool,
}

#[cfg(test)]
mod tests;
