//! What a modifier with a fixed kind of value offers, and what each line says it means.

use super::HAS_VALUES;
use crate::day_chip::short_date_from;
use crate::search::during;
use crate::search_filters::during_label;
use chrono::{Days, Months, NaiveDate};

/// The periods offered after `during:`.
const PERIODS: [&str; 5] = [
    "this week",
    "this month",
    "last month",
    "this year",
    "last year",
];

/// The values of modifier `name` (lowercase) that start with `typed`, each with its detail.
pub(super) fn values(name: &str, typed: &str, today: NaiveDate) -> Vec<(String, String)> {
    let typed = typed.to_lowercase();
    let starts = |v: &str| v.starts_with(&typed);
    let plain = |v: &str, detail: &str| (v.to_string(), detail.to_string());
    match name {
        "has" => {
            let found = HAS_VALUES.iter().filter(|v| starts(v));
            found.map(|v| plain(v, "")).collect()
        }
        "is" => [
            ("thread", "replies in threads"),
            ("saved", "your saved items"),
        ]
        .into_iter()
        .filter(|(v, _)| starts(v))
        .map(|(v, detail)| plain(v, detail))
        .collect(),
        "before" | "after" | "on" => days(&typed, today),
        "during" => PERIODS
            .into_iter()
            .filter(|v| starts(v))
            .filter_map(|v| {
                let range = during(v, today)?;
                Some((v.to_string(), during_label(&range, today)))
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// Today and yesterday by their words; a week and a month ago as their dates, only while
/// nothing is typed: a date typed by hand is never offered another.
fn days(typed: &str, today: NaiveDate) -> Vec<(String, String)> {
    let yesterday = today.checked_sub_days(Days::new(1));
    let mut out: Vec<(String, String)> = [("today", Some(today)), ("yesterday", yesterday)]
        .into_iter()
        .filter(|(word, _)| word.starts_with(typed))
        .filter_map(|(word, d)| Some((word.to_string(), short_date_from(d?, today))))
        .collect();
    if typed.is_empty() {
        let ago = [
            (today.checked_sub_days(Days::new(7)), "A week ago"),
            (today.checked_sub_months(Months::new(1)), "A month ago"),
        ];
        let dates = ago.into_iter();
        out.extend(dates.filter_map(|(d, label)| Some((d?.to_string(), label.to_string()))));
    }
    out
}
