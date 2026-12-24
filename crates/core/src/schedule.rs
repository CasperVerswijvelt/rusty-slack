//! Scheduling times (D22): the send button's menu rows, the custom date and time, their limits
//! and labels. Pure. Times read on the picked 12 or 24-hour clock, as messages do.

use crate::display::HourClock;
use chrono::{DateTime, Datelike, Duration, NaiveDate, TimeZone, Timelike, Weekday};
use chrono_tz::Tz;

const MINUTE: i64 = 60;
const DAY: i64 = 24 * 60 * MINUTE;
/// The furthest a reminder or the end of a status may be.
const YEAR: i64 = 365 * DAY;
/// The hour "Later today", "Tomorrow" and "Monday" send at.
const MORNING: u32 = 9;
const AFTERNOON: u32 = 13;

pub(crate) const BAD_DATE: &str = "Enter a date such as 2026-12-24, Dec 24 or tomorrow.";
const PASSED: &str = "That time has passed.";
const OVER_A_YEAR: &str = "Pick a time within a year.";
pub(crate) const BAD_TIME: &str = "That time does not exist on that day.";

/// What a custom time is for: its limits differ.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Purpose {
    /// A scheduled message: 5 minutes to 120 days ahead.
    Schedule,
    /// A reminder: 1 minute to 1 year ahead.
    Remind,
}

/// A row of the send button's menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScheduleOption {
    /// "Tomorrow at 9:00".
    pub label: String,
    /// Unix seconds.
    pub post_at: i64,
}

/// `date` at `h:m` in `tz` as unix seconds; the earlier of an ambiguous time, `None` for a
/// time inside a clock change's gap or out of range.
pub(crate) fn at(date: NaiveDate, h: u32, m: u32, tz: Tz) -> Option<i64> {
    let t = date.and_hms_opt(h, m, 0)?;
    tz.from_local_datetime(&t).earliest().map(|d| d.timestamp())
}

pub(crate) fn local(t: i64, tz: Tz) -> DateTime<Tz> {
    tz.timestamp_opt(t, 0)
        .single()
        .unwrap_or_else(|| tz.timestamp_opt(0, 0).unwrap())
}

/// The send button's menu at `now` (D22), in the zone of `now`: Later today before 8:00 (9:00)
/// or until noon (13:00), Tomorrow 9:00 on a weekday afternoon up to Thursday, then Monday
/// 9:00 ("Next Monday" on a Monday). Custom time follows these in the app.
pub fn schedule_options(now: DateTime<Tz>, clock: HourClock) -> Vec<ScheduleOption> {
    let tz = now.timezone();
    let today = now.date_naive();
    let day = today.weekday();
    let mut out = Vec::new();
    let mut add = |label: String, date: NaiveDate, h: u32| {
        if let Some(post_at) = at(date, h, 0, tz) {
            out.push(ScheduleOption { label, post_at });
        }
    };
    if day.num_days_from_monday() < 5 {
        match now.hour() {
            0..=7 => add(
                format!("Later today at {}", clock.unpadded(MORNING, 0)),
                today,
                MORNING,
            ),
            8..=11 => add(
                format!("Later today at {}", clock.unpadded(AFTERNOON, 0)),
                today,
                AFTERNOON,
            ),
            _ if day != Weekday::Fri => add(
                format!("Tomorrow at {}", clock.unpadded(MORNING, 0)),
                today + Duration::days(1),
                MORNING,
            ),
            _ => {}
        }
    }
    let monday = today + Duration::days(7 - i64::from(day.num_days_from_monday()));
    let name = if day == Weekday::Mon {
        "Next Monday"
    } else {
        "Monday"
    };
    add(
        format!("{name} at {}", clock.unpadded(MORNING, 0)),
        monday,
        MORNING,
    );
    out
}

/// A date in the modal's field: "Today", "Tomorrow", else "Monday, December 21".
pub fn date_label(date: NaiveDate, now: DateTime<Tz>) -> String {
    match (date - now.date_naive()).num_days() {
        0 => "Today".into(),
        1 => "Tomorrow".into(),
        _ => date.format("%A, %B %-d").to_string(),
    }
}

/// The date menu's days: today and the 13 after it, as (text `parse_custom` reads, label).
pub fn date_choices(now: DateTime<Tz>) -> Vec<(String, String)> {
    (0..14)
        .map(|n| now.date_naive() + Duration::days(n))
        .map(|d| (d.format("%Y-%m-%d").to_string(), date_label(d, now)))
        .collect()
}

/// What the date field shows for the text in it: the readable date when the text parses, else
/// `None`.
pub fn date_field_label(text: &str, tz: Tz) -> Option<String> {
    let now = now_in(tz);
    parse_date(text, now.date_naive()).map(|d| date_label(d, now))
}

/// The quarter-hour times of a day, in order: (hour, minute, "9:15").
pub fn quarter_hours(clock: HourClock) -> Vec<(u32, u32, String)> {
    (0..96)
        .map(|n| {
            let (h, m) = (n / 4, (n % 4) * 15);
            (h, m, clock.unpadded(h, m))
        })
        .collect()
}

/// The unix time of the date a person typed and a time picked, in the zone of `now`. Dates:
/// `2026-12-24`, `24/12/2026` (day first; `24/12` without a year), `Dec 24`, `24 Dec 2026`,
/// `today`, `tomorrow`, a weekday (the next one, a week on when today is that day). A date
/// without a year that has passed this year means next year.
pub fn parse_custom(
    date_text: &str,
    (h, m): (u32, u32),
    now: DateTime<Tz>,
) -> Result<i64, &'static str> {
    let date = parse_date(date_text, now.date_naive()).ok_or(BAD_DATE)?;
    at(date, h, m, now.timezone()).ok_or(BAD_TIME)
}

/// Whether `post_at` is inside the limits of `purpose` at `now` (both unix seconds); the reason
/// when not.
pub fn validate_custom(post_at: i64, now: i64, purpose: Purpose) -> Result<(), &'static str> {
    let (min, max, early, late) = match purpose {
        Purpose::Schedule => (
            5 * MINUTE,
            120 * DAY,
            "Pick a time at least 5 minutes from now.",
            "Pick a time within 120 days.",
        ),
        Purpose::Remind => (
            MINUTE,
            YEAR,
            "Pick a time at least 1 minute from now.",
            OVER_A_YEAR,
        ),
    };
    match post_at - now {
        d if d < min => Err(early),
        d if d > max => Err(late),
        _ => Ok(()),
    }
}

/// Whether a status may end at `end` when it is `now` (both unix seconds); the reason when not.
/// `kept`: it has that end already, however far.
pub(crate) fn check_status_end(end: i64, now: i64, kept: bool) -> Result<(), &'static str> {
    match end - now {
        ..=0 => Err(PASSED),
        d if d > YEAR && !kept => Err(OVER_A_YEAR),
        _ => Ok(()),
    }
}

/// The last day a status may end on, at `now` in `tz`.
pub(crate) fn last_status_day(now: i64, tz: Tz) -> NaiveDate {
    local(now + YEAR, tz).date_naive()
}

/// The schedule dialog's start: tomorrow at 9:00. The date reads as `parse_custom` takes it.
pub fn custom_default(now: DateTime<Tz>) -> (String, (u32, u32)) {
    let date = now.date_naive() + Duration::days(1);
    (date.format("%Y-%m-%d").to_string(), (MORNING, 0))
}

/// The Remind me dialog's start: an hour from now, up to the next quarter hour.
pub fn remind_custom_default(now: DateTime<Tz>) -> (String, (u32, u32)) {
    let step = 15 * MINUTE;
    let t = (now.timestamp() + 60 * MINUTE + step - 1) / step * step;
    let d = local(t, now.timezone());
    (d.format("%Y-%m-%d").to_string(), (d.hour(), d.minute()))
}

fn now_in(tz: Tz) -> DateTime<Tz> {
    local(crate::saved::now_secs(), tz)
}

/// [`date_choices`] at the current time in `tz`.
pub fn date_choices_now(tz: Tz) -> Vec<(String, String)> {
    date_choices(now_in(tz))
}

/// [`schedule_options`] at the current time in `tz`.
pub fn schedule_options_now(tz: Tz, clock: HourClock) -> Vec<ScheduleOption> {
    schedule_options(now_in(tz), clock)
}

/// The dialog's start for `purpose` at the current time in `tz`.
pub fn custom_default_now(purpose: Purpose, tz: Tz) -> (String, (u32, u32)) {
    match purpose {
        Purpose::Schedule => custom_default(now_in(tz)),
        Purpose::Remind => remind_custom_default(now_in(tz)),
    }
}

/// The time a person typed and picked, parsed and checked against the limits of `purpose` at
/// the current time in `tz`: unix seconds, or what to tell them.
pub fn check_custom_now(
    date_text: &str,
    time: (u32, u32),
    purpose: Purpose,
    tz: Tz,
) -> Result<i64, &'static str> {
    let now = now_in(tz);
    let post_at = parse_custom(date_text, time, now)?;
    validate_custom(post_at, now.timestamp(), purpose)?;
    Ok(post_at)
}

/// When a scheduled message goes, at `now`: "Today at 13:00", "Tomorrow at 9:00", "Monday at
/// 9:00" (within a week), else "Dec 24th at 9:00".
pub fn when_label(now: i64, post_at: i64, tz: Tz, clock: HourClock) -> String {
    let (n, d) = (local(now, tz), local(post_at, tz));
    let at = clock.unpadded(d.hour(), d.minute());
    match (d.date_naive() - n.date_naive()).num_days() {
        0 => format!("Today at {at}"),
        1 => format!("Tomorrow at {at}"),
        2..=6 => format!("{} at {at}", d.format("%A")),
        _ => {
            format!("{} at {at}", crate::search_state::day_label(&d, None))
        }
    }
}

/// "Today at 9:00" read inside a sentence: "today at 9:00".
pub(crate) fn sentence(label: String) -> String {
    if label.starts_with("Today") || label.starts_with("Tomorrow") {
        label.to_lowercase()
    } else {
        label
    }
}

const MONTHS: [&str; 12] = [
    "january",
    "february",
    "march",
    "april",
    "may",
    "june",
    "july",
    "august",
    "september",
    "october",
    "november",
    "december",
];
const DAYS: [(&str, Weekday); 7] = [
    ("monday", Weekday::Mon),
    ("tuesday", Weekday::Tue),
    ("wednesday", Weekday::Wed),
    ("thursday", Weekday::Thu),
    ("friday", Weekday::Fri),
    ("saturday", Weekday::Sat),
    ("sunday", Weekday::Sun),
];

/// A name of at least 3 letters that starts a full `names` entry.
fn named<T: Copy>(word: &str, names: impl IntoIterator<Item = (&'static str, T)>) -> Option<T> {
    let word = word.trim_end_matches('.');
    (word.len() >= 3)
        .then(|| names.into_iter().find(|(n, _)| n.starts_with(word)))
        .flatten()
        .map(|(_, v)| v)
}

/// `date` with no year: this year's, else next year's when that has passed.
fn yearless(today: NaiveDate, month: u32, day: u32) -> Option<NaiveDate> {
    // Feb 29 exists only in leap years: this year's may be missing, so try the next ones.
    let this = NaiveDate::from_ymd_opt(today.year(), month, day).filter(|d| *d >= today);
    this.or_else(|| (1..=8).find_map(|n| NaiveDate::from_ymd_opt(today.year() + n, month, day)))
}

fn year_of(s: &str) -> Option<i32> {
    let y: i32 = s.parse().ok()?;
    match s.len() {
        4 => Some(y),
        2 => Some(2000 + y),
        _ => None,
    }
}

pub(crate) fn parse_date(text: &str, today: NaiveDate) -> Option<NaiveDate> {
    let t = text.trim().to_lowercase();
    match t.as_str() {
        "today" => return Some(today),
        "tomorrow" => return Some(today + Duration::days(1)),
        _ => {}
    }
    if let Some(day) = named(&t, DAYS) {
        let ahead = (7 + day.num_days_from_monday() - today.weekday().num_days_from_monday()) % 7;
        return Some(today + Duration::days(if ahead == 0 { 7 } else { i64::from(ahead) }));
    }
    let numbers: Vec<&str> = t.split(['/', '.', '-']).map(str::trim).collect();
    if numbers.len() >= 2 && numbers.iter().all(|n| n.parse::<u32>().is_ok()) {
        let n: Vec<u32> = numbers.iter().filter_map(|n| n.parse().ok()).collect();
        return match (n.as_slice(), numbers.as_slice()) {
            // 2026-12-24
            ([y, m, d], [ys, ..]) if ys.len() == 4 => {
                NaiveDate::from_ymd_opt(i32::try_from(*y).ok()?, *m, *d)
            }
            // 24/12/2026
            ([d, m, _], [.., ys]) => NaiveDate::from_ymd_opt(year_of(ys)?, *m, *d),
            // 24/12
            ([d, m], _) => yearless(today, *m, *d),
            _ => None,
        };
    }
    // "Dec 24", "december 24th, 2026", "24 dec".
    let words: Vec<&str> = t
        .split(|c: char| c.is_whitespace() || c == ',')
        .filter(|w| !w.is_empty())
        .collect();
    let month = words
        .iter()
        .find_map(|w| named(w, MONTHS.iter().zip(1u32..).map(|(n, i)| (*n, i))))?;
    let digits = |w: &str| {
        let w = ["st", "nd", "rd", "th"]
            .iter()
            .find_map(|s| w.strip_suffix(s))
            .unwrap_or(w);
        (!w.is_empty() && w.bytes().all(|b| b.is_ascii_digit())).then(|| w.to_string())
    };
    let nums: Vec<String> = words.iter().filter_map(|w| digits(w)).collect();
    match nums.as_slice() {
        [d] => yearless(today, month, d.parse().ok()?),
        [d, y] if y.len() == 4 => NaiveDate::from_ymd_opt(year_of(y)?, month, d.parse().ok()?),
        _ => None,
    }
}
