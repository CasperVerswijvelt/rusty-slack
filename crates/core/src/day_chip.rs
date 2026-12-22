//! The day chip of the message list: its label, and the list items a day chip sits in.
//!
//! Every day of messages opens with a [`ListItem::Day`], which the app draws as the chip on a
//! line between two days and marks as a sticky header, so Rune holds it at the top while its
//! day scrolls and the next day's chip pushes it out. Which day shows at the top is therefore
//! the nearest day item above the first visible row.

use crate::view::MessageRow;
use chrono::{DateTime, Datelike, NaiveDate, TimeZone, Utc};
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
    /// The text of a day item's chip today in `tz`; `None` for a message.
    pub fn chip_label(&self, tz: chrono_tz::Tz) -> Option<String> {
        match self {
            ListItem::Day { day, .. } => Some(day_chip_label(*day, today_in(tz))),
            ListItem::Message(_) => None,
        }
    }
}

impl MessageRow {
    /// The text of the chip of the day this row opens, today in `tz`.
    pub fn day_label(&self, tz: chrono_tz::Tz) -> Option<String> {
        self.day.map(|d| day_chip_label(d, today_in(tz)))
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
    let base = day.format("%A, %-d %B");
    if day.year() == today.year() {
        base.to_string()
    } else {
        format!("{base} {}", day.year())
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

/// The indices of the day items, the sticky headers of the list.
pub fn header_items(items: &[ListItem]) -> Vec<usize> {
    (0..items.len())
        .filter(|&i| matches!(items[i], ListItem::Day { .. }))
        .collect()
}
