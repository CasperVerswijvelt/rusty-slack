//! Dates and times of an app's pickers: typed, shown, and as Slack sends them. Any date goes,
//! past ones too.

use super::Choice;
use super::control::Kind;
use crate::display::HourClock;
use crate::schedule::{self, BAD_DATE, BAD_TIME};
use crate::search_state::day_label;
use chrono::{DateTime, Datelike, NaiveDate, NaiveTime, Timelike, Utc};
use chrono_tz::Tz;

const BAD_CLOCK: &str = "Enter a time such as 9:30 or 14:00.";

/// The date a person typed on the day `today`, in the forms the schedule dialog reads. One
/// without a year that has passed means next year.
pub fn typed_date(text: &str, today: NaiveDate) -> Result<NaiveDate, &'static str> {
    schedule::parse_date(text, today).ok_or(BAD_DATE)
}

/// The time a person typed: `9:30`, `9.30`, `0930`, `9`, each with `am` or `pm` if they like.
pub fn typed_time(text: &str) -> Result<NaiveTime, &'static str> {
    clock_time(text).ok_or(BAD_CLOCK)
}

fn clock_time(text: &str) -> Option<NaiveTime> {
    let t = text.trim().to_lowercase();
    let half = |s: &str| t.strip_suffix(s).map(|t| t.trim_end().to_string());
    let (digits, half_day) = match (half("am"), half("pm")) {
        (Some(t), _) => (t, Some(0)),
        (_, Some(t)) => (t, Some(12)),
        _ => (t.clone(), None),
    };
    let (h, m) = match digits.split_once([':', '.']) {
        Some((h, m)) if m.len() == 2 => (h, m),
        Some(_) => return None,
        None if digits.is_ascii() && matches!(digits.len(), 3 | 4) => {
            digits.split_at(digits.len() - 2)
        }
        None => (digits.as_str(), "0"),
    };
    let number = |s: &str| -> Option<u32> {
        let plain = matches!(s.len(), 1 | 2) && s.bytes().all(|b| b.is_ascii_digit());
        plain.then(|| s.parse().ok())?
    };
    let (h, m) = (number(h)?, number(m)?);
    let h = match half_day {
        Some(hours) if (1..=12).contains(&h) => h % 12 + hours,
        Some(_) => return None,
        None => h,
    };
    NaiveTime::from_hms_opt(h, m, 0)
}

/// `date` at `time` in `tz` as unix seconds: the earlier of a time that comes twice, an error
/// for one a clock change skips.
pub fn unix_at(date: NaiveDate, time: NaiveTime, tz: Tz) -> Result<i64, &'static str> {
    schedule::at(date, time.hour(), time.minute(), tz).ok_or(BAD_TIME)
}

/// The choice the typed fields of a picker of `kind` make, or what to tell the person. A date
/// picker reads only `date`, a time picker only `time`.
pub fn typed_choice(
    kind: Kind,
    date: &str,
    time: &str,
    today: NaiveDate,
    tz: Tz,
) -> Result<Choice, &'static str> {
    Ok(match kind {
        Kind::Date => Choice::Date(typed_date(date, today)?),
        Kind::Time => Choice::Time(typed_time(time)?),
        _ => Choice::DateTime(unix_at(typed_date(date, today)?, typed_time(time)?, tz)?),
    })
}

/// What the date and time fields of a picker show for `choice`, as they read it back.
pub fn typed_fields(choice: Option<&Choice>, tz: Tz, clock: HourClock) -> (String, String) {
    let (date, time) = match choice {
        Some(Choice::Date(d)) => (Some(*d), None),
        Some(Choice::Time(t)) => (None, Some(*t)),
        Some(Choice::DateTime(t)) => {
            let t = schedule::local(*t, tz);
            (Some(t.date_naive()), Some(t.time()))
        }
        _ => (None, None),
    };
    (
        date.map(wire_date).unwrap_or_default(),
        time.map(|t| time_text(t, clock)).unwrap_or_default(),
    )
}

/// The quarter hour after or before the typed time, with its place among the day's, wrapping.
/// Without a time, 9:00.
pub fn step_time(typed: &str, later: bool, clock: HourClock) -> (usize, String) {
    let i = match clock_time(typed) {
        None => 36,
        Some(t) => {
            let minutes = t.hour() * 60 + t.minute();
            let next = if later {
                minutes / 15 + 1
            } else {
                minutes.div_ceil(15) + 95
            };
            next % 96
        }
    };
    (i as usize, clock.unpadded(i / 4, (i % 4) * 15))
}

/// "Dec 24th", with the year when it is not this one in `tz`.
pub fn date_text(date: NaiveDate, tz: Tz) -> String {
    date_text_at(date, tz, Utc::now())
}

pub(super) fn date_text_at(date: NaiveDate, tz: Tz, now: DateTime<Utc>) -> String {
    let year = now.with_timezone(&tz).year();
    day_label(&date.and_time(NaiveTime::MIN).and_utc(), Some(year))
}

/// "9:30".
pub fn time_text(time: NaiveTime, clock: HourClock) -> String {
    clock.unpadded(time.hour(), time.minute())
}

/// "Dec 24th at 9:30" of unix seconds, in `tz`.
pub fn date_time_text(t: i64, tz: Tz, clock: HourClock) -> String {
    let t = schedule::local(t, tz);
    format!(
        "{} at {}",
        date_text(t.date_naive(), tz),
        time_text(t.time(), clock)
    )
}

pub(super) fn wire_date(date: NaiveDate) -> String {
    date.format("%Y-%m-%d").to_string()
}

pub(super) fn wire_time(time: NaiveTime) -> String {
    time.format("%H:%M").to_string()
}

pub(super) fn read_date(s: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(s, "%Y-%m-%d").ok()
}

pub(super) fn read_time(s: &str) -> Option<NaiveTime> {
    NaiveTime::parse_from_str(s, "%H:%M").ok()
}

pub(super) fn read_unix(s: &str) -> Option<i64> {
    let t = s.parse().ok()?;
    DateTime::from_timestamp(t, 0).map(|_| t)
}
