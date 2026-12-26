//! What the reply bar under a thread's parent shows.

use crate::display::HourClock;
use crate::media::MediaKey;
use crate::mrkdwn::NameLookup;
use crate::view::{MessageRow, clock_label, initial, local_time, reply_label};
use chrono::NaiveDate;
use slack_store::MessageRecord;

/// The most repliers a bar pictures, as Slack lists them.
pub(crate) const MAX_REPLIERS: usize = 5;

#[derive(Debug, Clone, PartialEq)]
pub struct Replier {
    pub avatar: Option<MediaKey>,
    /// Drawn until the picture is there.
    pub initial: String,
}

/// The newest reply of a thread. Its words depend on the day they are read on, so they are
/// made when the row is drawn.
#[derive(Debug, Clone, PartialEq)]
pub struct LastReply {
    /// The local day of the reply.
    pub day: NaiveDate,
    /// Its time on the chosen clock.
    pub time: String,
}

impl LastReply {
    /// "today at 16:28", "yesterday at 4:28 PM", "3 days ago", "2 months ago".
    fn when(&self, today: NaiveDate) -> String {
        let ago = |n: i64, unit: &str| match n {
            1 => format!("1 {unit} ago"),
            n => format!("{n} {unit}s ago"),
        };
        // A day after today is a clock that runs ahead.
        match (today - self.day).num_days() {
            ..=0 => format!("today at {}", self.time),
            1 => format!("yesterday at {}", self.time),
            d @ 2..30 => ago(d, "day"),
            d @ 30..365 => ago(d / 30, "month"),
            d => ago(d / 365, "year"),
        }
    }
}

pub(crate) fn repliers(m: &MessageRecord, names: &impl NameLookup) -> Vec<Replier> {
    if m.reply_count == 0 {
        return Vec::new();
    }
    let ids = m.reply_users.iter().take(MAX_REPLIERS);
    ids.map(|id| Replier {
        avatar: names.avatar(id).map(MediaKey),
        initial: initial(&names.user(id).unwrap_or_else(|| id.clone())),
    })
    .collect()
}

pub(crate) fn last_reply(
    m: &MessageRecord,
    tz: chrono_tz::Tz,
    clock: HourClock,
) -> Option<LastReply> {
    let ts = m.latest_reply.as_deref().filter(|_| m.reply_count > 0)?;
    Some(LastReply {
        day: local_time(ts, tz).date_naive(),
        time: clock_label(ts, tz, clock),
    })
}

impl MessageRow {
    /// "Last reply today at 16:28", on `today`.
    pub fn last_reply_label(&self, today: NaiveDate) -> Option<String> {
        let last = self.last_reply.as_ref()?;
        Some(format!("Last reply {}", last.when(today)))
    }

    /// "3 replies, last reply today at 16:28".
    pub(crate) fn replies_sentence(&self, today: NaiveDate) -> String {
        let mut s = reply_label(self.reply_count);
        if let Some(last) = &self.last_reply {
            s.push_str(", last reply ");
            s.push_str(&last.when(today));
        }
        s
    }

    /// The reply bar's name.
    pub fn reply_bar_label(&self, today: NaiveDate) -> String {
        format!("{}. View thread", self.replies_sentence(today))
    }
}

#[cfg(test)]
mod tests;
