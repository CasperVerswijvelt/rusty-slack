//! The bar over a conversation whose first unread message is above what you see: what it
//! counts, its text, when it shows and where a click goes.

use crate::day_chip::{day_chip_label, day_in};
use crate::model::Model;
use crate::source::SlackSource;
use crate::sync::Ctx;
use crate::view::{clock_label, ts_num};
use chrono::{DateTime, NaiveDate};
use slack_store::MessageRecord;
use std::sync::Arc;

/// The unread messages of the open conversation, counted from its "New" divider.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnreadBar {
    /// The first unread message; `None` when it is older than the loaded ones.
    pub first: Option<String>,
    /// Unread messages of others that are loaded; with `more`, at least this many.
    pub count: usize,
    pub more: bool,
    /// The ts the unread messages start at: the first one's, else the read cursor's.
    pub since: String,
}

/// Where the first unread message is, seen from the rows on screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BarSight {
    /// The list did not report its rows yet.
    Unknown,
    Above,
    /// On screen: the bar has done its work.
    Seen,
    Below,
}

impl UnreadBar {
    /// "3 new messages since 09:41", "50+ new messages since 09:41 yesterday".
    pub fn text(&self, today: NaiveDate, tz: chrono_tz::Tz) -> String {
        let plus = if self.more { "+" } else { "" };
        let noun = if self.count == 1 && !self.more {
            "message"
        } else {
            "messages"
        };
        let secs = ts_num(&self.since).0;
        let day = day_in(DateTime::from_timestamp(secs, 0).unwrap_or_default(), tz);
        let clock = clock_label(&self.since, tz);
        let since = if day == today {
            clock
        } else if today.pred_opt() == Some(day) {
            format!("{clock} yesterday")
        } else {
            format!("{clock} on {}", day_chip_label(day, today))
        };
        format!("{}{plus} new {noun} since {since}", self.count)
    }

    /// `shown`: the ts of the rows on screen; `loaded`: whether a ts is a row of this list (a
    /// report of the list before it is not).
    pub fn sight(&self, shown: &[String], loaded: impl Fn(&str) -> bool) -> BarSight {
        let mut shown = shown.iter().filter(|ts| loaded(ts)).peekable();
        if shown.peek().is_none() {
            return BarSight::Unknown;
        }
        let Some(first) = &self.first else {
            return BarSight::Above;
        };
        let first = ts_num(first);
        let (mut older, mut newer) = (false, false);
        for ts in shown {
            match ts_num(ts).cmp(&first) {
                std::cmp::Ordering::Less => older = true,
                std::cmp::Ordering::Equal => return BarSight::Seen,
                std::cmp::Ordering::Greater => newer = true,
            }
        }
        match (older, newer) {
            (false, true) => BarSight::Above,
            (true, false) => BarSight::Below,
            _ => BarSight::Seen,
        }
    }
}

/// The unread messages of `msgs` (oldest first) after `cursor`, not your own. `older`, `newer`:
/// messages exist before the first or after the last of `msgs`.
pub(crate) fn unread_bar(
    msgs: &[MessageRecord],
    cursor: &str,
    me: Option<&str>,
    older: bool,
    newer: bool,
) -> Option<UnreadBar> {
    let read = ts_num(cursor);
    let from = msgs.partition_point(|m| ts_num(&m.ts) <= read);
    let mut unread = msgs[from..]
        .iter()
        .filter(|m| me.is_none() || m.user.as_deref() != me);
    let first = unread.next()?;
    let count = 1 + unread.count();
    // Every loaded row is unread and more lie before them.
    let unloaded = from == 0 && older;
    let since = match unloaded {
        // A never-read conversation has no cursor time.
        true if read.0 > 0 => cursor.to_string(),
        _ => first.ts.clone(),
    };
    Some(UnreadBar {
        first: (!unloaded).then(|| first.ts.clone()),
        count,
        more: unloaded || newer,
        since,
    })
}

impl Model {
    /// The bar of the open conversation; `None` once seen or marked read.
    pub(crate) fn unread_bar(&self) -> Option<UnreadBar> {
        if self.bar_done {
            return None;
        }
        unread_bar(
            &self.messages,
            self.divider_cursor.as_deref()?,
            self.self_id.as_deref(),
            self.has_older(),
            self.window.newer,
        )
    }

    /// The bar of `channel` leaves until it is opened again. Returns whether it was there.
    pub(crate) fn dismiss_bar(&mut self, channel: &str) -> bool {
        if self.selected.as_deref() != Some(channel) || self.bar_done {
            return false;
        }
        self.bar_done = true;
        true
    }
}

/// [`crate::Command::JumpToUnread`]: scrolls to the first unread message of `channel`, loading
/// a window around the read cursor when it is not among the rows.
pub(crate) fn jump<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, channel: String) {
    let (cursor, loaded) = {
        let m = ctx.model.lock().unwrap();
        if m.selected.as_deref() != Some(channel.as_str()) {
            return;
        }
        let Some(cursor) = m.divider_cursor.clone() else {
            return;
        };
        (cursor, m.unread_bar().and_then(|b| b.first))
    };
    match loaded {
        Some(ts) => {
            ctx.model.lock().unwrap().scroll_to_row(ts);
            ctx.publish();
        }
        None => crate::window::jump_after(ctx, channel, cursor),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 2026-12-18 09:41 UTC.
    const AT: i64 = 1_797_586_860;

    fn rec(secs: i64, user: &str) -> MessageRecord {
        crate::sync::records(
            "C1",
            vec![slack_api::Message {
                ts: format!("{secs}.000100"),
                user: Some(user.into()),
                ..Default::default()
            }],
        )
        .remove(0)
    }

    fn ts(secs: i64) -> String {
        format!("{secs}.000100")
    }

    fn bar(msgs: &[MessageRecord], cursor: i64, older: bool) -> Option<UnreadBar> {
        unread_bar(msgs, &ts(cursor), Some("U0"), older, false)
    }

    #[test]
    fn counts_the_unread_of_others_from_the_cursor() {
        let msgs = [
            rec(AT - 60, "U1"),
            rec(AT, "U1"),
            rec(AT + 60, "U0"),
            rec(AT + 120, "U2"),
        ];
        let got = bar(&msgs, AT - 60, true).unwrap();
        assert_eq!((got.count, got.more), (2, false));
        assert_eq!(got.first, Some(ts(AT)));
        assert_eq!(got.since, ts(AT));
        assert_eq!(bar(&msgs, AT + 120, true), None);
        // Only your own after the cursor: nothing new.
        assert_eq!(bar(&msgs[..3], AT, false), None);
        // All loaded are unread, and nothing older exists: the first is known.
        assert_eq!(
            bar(&msgs, AT - 600, false).unwrap().first,
            Some(ts(AT - 60))
        );
    }

    #[test]
    fn more_unread_than_loaded_say_so() {
        let msgs = [rec(AT, "U1"), rec(AT + 60, "U1")];
        let got = bar(&msgs, AT - 600, true).unwrap();
        assert_eq!((got.first.clone(), got.count, got.more), (None, 2, true));
        assert_eq!(got.since, ts(AT - 600), "since the cursor");
        // A never-read conversation: since the oldest loaded.
        let never = unread_bar(&msgs, "0000000000.000000", None, true, false).unwrap();
        assert_eq!(never.since, ts(AT));
        // A jumped window has newer ones.
        let jumped = unread_bar(&msgs, &ts(AT), None, false, true).unwrap();
        assert!(jumped.more);
    }

    #[test]
    fn the_text_names_the_day_once_it_is_not_today() {
        let tz = chrono_tz::Tz::UTC;
        let day = |d| NaiveDate::from_ymd_opt(2026, 12, d).unwrap();
        let mut got = bar(&[rec(AT, "U1")], AT - 60, false).unwrap();
        assert_eq!(got.text(day(18), tz), "1 new message since 09:41");
        got.count = 3;
        assert_eq!(
            got.text(day(19), tz),
            "3 new messages since 09:41 yesterday"
        );
        got.count = 50;
        got.more = true;
        assert_eq!(
            got.text(day(21), tz),
            "50+ new messages since 09:41 on Friday, 18 December"
        );
    }

    #[test]
    fn it_shows_only_while_the_first_unread_is_above() {
        let got = bar(&[rec(AT, "U1")], AT - 60, false).unwrap();
        let sight = |b: &UnreadBar, shown: &[i64]| {
            let shown: Vec<String> = shown.iter().map(|s| ts(*s)).collect();
            b.sight(&shown, |t| t != ts(1))
        };
        assert_eq!(sight(&got, &[]), BarSight::Unknown);
        assert_eq!(sight(&got, &[1]), BarSight::Unknown, "another list's rows");
        assert_eq!(sight(&got, &[AT + 60]), BarSight::Above);
        assert_eq!(sight(&got, &[AT - 60, AT]), BarSight::Seen);
        assert_eq!(sight(&got, &[AT - 60]), BarSight::Below);
        let unloaded = UnreadBar { first: None, ..got };
        assert_eq!(sight(&unloaded, &[AT]), BarSight::Above);
    }
}
