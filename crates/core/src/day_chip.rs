//! The day chip of the message list: its label, and the list items a day chip sits in.
//!
//! Every day of messages opens with a [`ListItem::Day`], which the app draws as the chip on a
//! line between two days and marks as a sticky header, so Rune holds it at the top while its
//! day scrolls and the next day's chip pushes it out. Which day shows at the top is therefore
//! the nearest day item above the first visible row.

use crate::view::MessageRow;
use chrono::{DateTime, Datelike, Months, NaiveDate, TimeZone, Utc};
use std::borrow::Borrow;

/// One row of the message list: a day chip or a message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ListItem {
    /// The chip of `day`, above message `row` (the first of that day).
    Day { day: NaiveDate, row: usize },
    /// The message row at this index of the view's rows.
    Message(usize),
}

impl ListItem {
    /// The text of a day item's chip on `today`; `None` for a message.
    pub fn chip_label(&self, today: NaiveDate) -> Option<String> {
        match self {
            ListItem::Day { day, .. } => Some(day_chip_label(*day, today)),
            ListItem::Message(_) => None,
        }
    }
}

impl MessageRow {
    /// The text of the chip of the day this row opens, on `today`.
    pub fn day_label(&self, today: NaiveDate) -> Option<String> {
        self.day.map(|d| day_chip_label(d, today))
    }
}

/// The chip's text: "Today", "Yesterday", else "Thursday, 17 December", with the year added
/// when `day` is not in the year of `today`.
pub fn day_chip_label(day: NaiveDate, today: NaiveDate) -> String {
    if day == today {
        return "Today".into();
    }
    if today.pred_opt() == Some(day) {
        return "Yesterday".into();
    }
    let base = long_date(day);
    if day.year() == today.year() {
        base
    } else {
        format!("{base} {}", day.year())
    }
}

/// "Thursday, 17 December": the app's order for a day written out.
pub(crate) fn long_date(day: NaiveDate) -> String {
    day.format("%A, %-d %B").to_string()
}

/// A short date, month first: "Dec 14".
pub(crate) fn short_date(day: NaiveDate) -> String {
    day.format("%b %-d").to_string()
}

/// [`short_date`], with the year when it is not `today`'s: "Dec 14, 2025".
pub(crate) fn short_date_from(day: NaiveDate, today: NaiveDate) -> String {
    match day.year() == today.year() {
        true => short_date(day),
        false => format!("{}, {}", short_date(day), day.year()),
    }
}

/// The local day of instant `at` in `tz`.
pub fn day_in(at: DateTime<Utc>, tz: chrono_tz::Tz) -> NaiveDate {
    tz.from_utc_datetime(&at.naive_utc()).date_naive()
}

/// Today in `tz`.
pub fn today_in(tz: chrono_tz::Tz) -> NaiveDate {
    day_in(Utc::now(), tz)
}

/// The list's items for `rows`: a day item before each row that starts a day.
pub fn list_items<R: Borrow<MessageRow>>(rows: &[R]) -> Vec<ListItem> {
    let mut out = Vec::with_capacity(rows.len() + 8);
    for (i, r) in rows.iter().enumerate() {
        if let Some(day) = r.borrow().day {
            out.push(ListItem::Day { day, row: i });
        }
        out.push(ListItem::Message(i));
    }
    out
}

/// Whether the next row after the one of `ts` opens another day.
pub fn ends_day<R: Borrow<MessageRow>>(rows: &[R], ts: &str) -> bool {
    let at = rows.iter().position(|r| r.borrow().ts == ts);
    let next = at.and_then(|i| rows.get(i + 1));
    next.is_some_and(|r| r.borrow().day.is_some())
}

/// The indices of the day items, the sticky headers of the list.
pub fn header_items(items: &[ListItem]) -> Vec<usize> {
    (0..items.len())
        .filter(|&i| matches!(items[i], ListItem::Day { .. }))
        .collect()
}

/// Where the day chip's "Jump to" menu goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JumpTarget {
    Today,
    Yesterday,
    /// Seven days ago.
    LastWeek,
    /// The same day one month ago, clamped to that month's last day.
    LastMonth,
    /// The oldest message.
    Beginning,
    Day(NaiveDate),
}

impl JumpTarget {
    /// The local day the jump starts at, given today; `None` for the beginning.
    pub fn day(self, today: NaiveDate) -> Option<NaiveDate> {
        match self {
            JumpTarget::Today => Some(today),
            JumpTarget::Yesterday => today.pred_opt(),
            JumpTarget::LastWeek => today.checked_sub_days(chrono::Days::new(7)),
            JumpTarget::LastMonth => today.checked_sub_months(Months::new(1)),
            JumpTarget::Beginning => None,
            JumpTarget::Day(d) => Some(d),
        }
    }
}

/// Where a jump asks Slack: `anchor` is the ts just before the target, so `latest=anchor` is the
/// context before it and `oldest=anchor` the messages from it on. `start` is the first ts that
/// counts as the target.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JumpPoint {
    pub anchor: String,
    pub start: String,
}

/// The jump point of `target` at `now` in `tz`: the first instant of its local day.
pub fn jump_point(target: JumpTarget, now: DateTime<Utc>, tz: chrono_tz::Tz) -> JumpPoint {
    let Some(day) = target.day(day_in(now, tz)) else {
        // Slack reads `oldest=0` as no bound; one microsecond makes it a bound.
        return JumpPoint {
            anchor: "0.000001".into(),
            start: "0.000001".into(),
        };
    };
    let start = format!("{}.000000", day_start(day, tz).timestamp());
    JumpPoint {
        anchor: crate::read_state::ts_before(&start),
        start,
    }
}

/// The next local midnight after `now` in `tz`: when "Today" turns into "Yesterday".
pub fn next_midnight(now: DateTime<Utc>, tz: chrono_tz::Tz) -> DateTime<Utc> {
    let next = day_in(now, tz).succ_opt().unwrap_or_default();
    day_start(next, tz)
}

/// The first instant of `day` in `tz`. When midnight does not exist (a clock change at 00:00)
/// it is the first instant that does.
fn day_start(day: NaiveDate, tz: chrono_tz::Tz) -> DateTime<Utc> {
    let midnight = day.and_hms_opt(0, 0, 0).unwrap_or_default();
    (0..48)
        .find_map(|half_hours| {
            let t = midnight + chrono::Duration::minutes(30 * half_hours);
            tz.from_local_datetime(&t).earliest()
        })
        .map_or_else(|| midnight.and_utc(), |t| t.with_timezone(&Utc))
}
