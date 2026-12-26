//! Due times of saved items (D7): their label and the "Remind me" choices. Pure.

use crate::display::HourClock;
use crate::notify_prefs::Choice;
use chrono::{DateTime, Datelike, Duration, NaiveTime, TimeZone, Timelike, Weekday};
use chrono_tz::Tz;
use serde::{Deserialize, Serialize};

const MINUTE: i64 = 60;
const HOUR: i64 = 60 * MINUTE;
const DAY: i64 = 24 * HOUR;

/// The time of day "Tomorrow" and "Next week" remind at: a half hour, saved as "HH:MM".
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct RemindTime {
    hour: u32,
    minute: u32,
}

impl Default for RemindTime {
    fn default() -> Self {
        RemindTime { hour: 9, minute: 0 }
    }
}

impl RemindTime {
    /// `None` when it is no half hour of a day.
    pub fn new(hour: u32, minute: u32) -> Option<Self> {
        (hour < 24 && (minute == 0 || minute == 30)).then_some(RemindTime { hour, minute })
    }

    pub fn label(self, clock: HourClock) -> String {
        clock.unpadded(self.hour, self.minute)
    }

    /// Every time that can be picked, `current` checked.
    pub fn choices(clock: HourClock, current: RemindTime) -> Vec<Choice<RemindTime>> {
        (0..48)
            .filter_map(|n| RemindTime::new(n / 2, n % 2 * 30))
            .map(|value| Choice {
                label: value.label(clock),
                value,
                checked: value == current,
            })
            .collect()
    }
}

impl TryFrom<String> for RemindTime {
    type Error = &'static str;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        let read = |t: &str| {
            let digits = t.len() == 2 && t.bytes().all(|b| b.is_ascii_digit());
            digits.then(|| t.parse().ok()).flatten()
        };
        text.split_once(':')
            .and_then(|(h, m)| RemindTime::new(read(h)?, read(m)?))
            .ok_or("not a half hour")
    }
}

impl From<RemindTime> for String {
    fn from(t: RemindTime) -> String {
        format!("{:02}:{:02}", t.hour, t.minute)
    }
}

fn local(t: i64, tz: Tz) -> DateTime<Tz> {
    tz.timestamp_opt(t, 0)
        .single()
        .unwrap_or_else(|| tz.timestamp_opt(0, 0).unwrap())
}

/// "3 hours", "1 minute".
fn amount(n: i64, unit: &str) -> String {
    match n {
        1 => format!("1 {unit}"),
        n => format!("{n} {unit}s"),
    }
}

/// How a due time reads at `now` (unix seconds): "Due in 20 minutes", "Due in 3 hours" (later
/// today), "Due tomorrow at 9:00", "Due Monday at 9:00" (within a week), "Due Dec 24th at
/// 9:00", or once passed "Overdue by 2 hours".
pub fn due_label(now: i64, due: i64, tz: Tz, clock: HourClock) -> String {
    let left = due - now;
    if left <= 0 {
        let late = -left;
        return match late {
            l if l < HOUR => format!("Overdue by {}", amount((l / MINUTE).max(1), "minute")),
            l if l < DAY => format!("Overdue by {}", amount(l / HOUR, "hour")),
            l => format!("Overdue by {}", amount(l / DAY, "day")),
        };
    }
    if left < HOUR {
        // Rounded up: 20 minutes from now still reads 20 a few seconds later.
        return format!("Due in {}", amount((left + MINUTE - 1) / MINUTE, "minute"));
    }
    let (n, d) = (local(now, tz), local(due, tz));
    let days = (d.date_naive() - n.date_naive()).num_days();
    let at = clock.unpadded(d.hour(), d.minute());
    match days {
        0 => format!("Due in {}", amount((left + HOUR / 2) / HOUR, "hour")),
        1 => format!("Due tomorrow at {at}"),
        2..=6 => format!("Due {} at {at}", d.format("%A")),
        _ => {
            format!("Due {} at {at}", crate::search_state::day_label(&d, None))
        }
    }
}

/// `date` at `at` in `tz`, as unix seconds; the earlier one of an ambiguous time, an hour later
/// in a gap.
fn time_on(date: chrono::NaiveDate, at: RemindTime, tz: Tz) -> i64 {
    let t = date.and_time(NaiveTime::from_hms_opt(at.hour, at.minute, 0).unwrap_or_default());
    tz.from_local_datetime(&t)
        .earliest()
        .or_else(|| tz.from_local_datetime(&(t + Duration::hours(1))).earliest())
        .map_or(0, |d| d.timestamp())
}

/// [`remind_options`] at the current time.
pub fn remind_options_now(tz: Tz, clock: HourClock, at: RemindTime) -> Vec<(String, i64)> {
    remind_options(crate::saved::now_secs(), tz, clock, at)
}

/// The "Remind me" choices at `now` (D7): label and due time (unix seconds).
pub fn remind_options(now: i64, tz: Tz, clock: HourClock, at: RemindTime) -> Vec<(String, i64)> {
    let today = local(now, tz).date_naive();
    let tomorrow = today + Duration::days(1);
    // The Monday after today: a week on when today is a Monday.
    let to_monday = 7 - i64::from(today.weekday().num_days_from_monday());
    let monday = today + Duration::days(to_monday);
    debug_assert_eq!(monday.weekday(), Weekday::Mon);
    let set = at.label(clock);
    vec![
        ("In 20 minutes".into(), now + 20 * MINUTE),
        ("In 1 hour".into(), now + HOUR),
        ("In 3 hours".into(), now + 3 * HOUR),
        (format!("Tomorrow at {set}"), time_on(tomorrow, at, tz)),
        (
            format!("Next week (Monday at {set})"),
            time_on(monday, at, tz),
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Wednesday 2026-12-16 at `h:m` in Brussels, as unix seconds.
    fn wed(h: u32, m: u32) -> i64 {
        chrono_tz::Europe::Brussels
            .with_ymd_and_hms(2026, 12, 16, h, m, 0)
            .unwrap()
            .timestamp()
    }

    #[test]
    fn due_label_cases() {
        let tz = chrono_tz::Europe::Brussels;
        let now = wed(10, 0);
        let label = |due: i64| due_label(now, due, tz, HourClock::TwentyFour);
        assert_eq!(label(now + 20 * MINUTE), "Due in 20 minutes");
        assert_eq!(label(now + 20 * MINUTE - 30), "Due in 20 minutes");
        assert_eq!(label(now + 30), "Due in 1 minute");
        assert_eq!(label(now + HOUR), "Due in 1 hour");
        assert_eq!(label(now + 3 * HOUR), "Due in 3 hours");
        assert_eq!(label(now + 3 * HOUR - 10 * MINUTE), "Due in 3 hours");
        assert_eq!(label(wed(9, 0) + DAY), "Due tomorrow at 9:00");
        // Late in the day: a time after midnight is tomorrow, not "in 3 hours".
        assert_eq!(
            due_label(wed(22, 0), wed(22, 0) + 3 * HOUR, tz, HourClock::TwentyFour),
            "Due tomorrow at 1:00"
        );
        assert_eq!(label(wed(9, 0) + 5 * DAY), "Due Monday at 9:00");
        assert_eq!(label(wed(14, 30) + 8 * DAY), "Due Dec 24th at 14:30");
        assert_eq!(label(now), "Overdue by 1 minute");
        assert_eq!(label(now - 5 * MINUTE), "Overdue by 5 minutes");
        assert_eq!(label(now - 2 * HOUR - 59), "Overdue by 2 hours");
        assert_eq!(label(now - HOUR), "Overdue by 1 hour");
        assert_eq!(label(now - 3 * DAY), "Overdue by 3 days");
    }

    #[test]
    fn remind_options_use_the_set_time_in_either_clock() {
        let tz = chrono_tz::Europe::Brussels;
        let at = RemindTime::new(14, 30).unwrap();
        for (clock, text) in [
            (HourClock::TwentyFour, "14:30"),
            (HourClock::Twelve, "2:30 PM"),
        ] {
            let opts = remind_options(wed(18, 0), tz, clock, at);
            assert_eq!(opts[3].0, format!("Tomorrow at {text}"));
            assert_eq!(opts[4].0, format!("Next week (Monday at {text})"));
            assert_eq!(local(opts[3].1, tz).format("%H:%M").to_string(), "14:30");
            assert_eq!(local(opts[4].1, tz).format("%H:%M").to_string(), "14:30");
        }
    }

    #[test]
    fn a_daylight_saving_day_gives_the_right_local_time() {
        let tz = chrono_tz::Europe::Brussels;
        let at = RemindTime::new(2, 30).unwrap();
        let tomorrow = |month, day| {
            let now = tz.with_ymd_and_hms(2027, month, day, 12, 0, 0).unwrap();
            let due = remind_options(now.timestamp(), tz, HourClock::TwentyFour, at)[3].1;
            local(due, tz).format("%d %H:%M %:z").to_string()
        };
        // 2:30 does not exist on March 28th: an hour later.
        assert_eq!(tomorrow(3, 27), "28 03:30 +02:00");
        // It happens twice on October 31st: the first one.
        assert_eq!(tomorrow(10, 30), "31 02:30 +02:00");
        // After the change the set time is the local one again.
        assert_eq!(tomorrow(3, 28), "29 02:30 +02:00");
        assert_eq!(tomorrow(10, 31), "01 02:30 +01:00");
    }

    #[test]
    fn remind_time_choices_are_half_hours_in_the_clock() {
        let current = RemindTime::new(13, 30).unwrap();
        let all = RemindTime::choices(HourClock::Twelve, current);
        assert_eq!(all.len(), 48);
        assert_eq!(all[0].label, "12:00 AM");
        assert_eq!(all[47].label, "11:30 PM");
        let checked: Vec<_> = all.iter().filter(|c| c.checked).collect();
        assert_eq!(checked.len(), 1);
        assert_eq!(
            (checked[0].value, checked[0].label.as_str()),
            (current, "1:30 PM")
        );
        assert_eq!(RemindTime::default().label(HourClock::TwentyFour), "9:00");
    }

    #[test]
    fn remind_options_next_week_is_monday() {
        let tz = chrono_tz::Europe::Brussels;
        // Every weekday, Monday 2026-12-14 to Sunday 2026-12-20.
        for d in 14..=20 {
            let now = tz.with_ymd_and_hms(2026, 12, d, 18, 0, 0).unwrap();
            let opts = remind_options(
                now.timestamp(),
                tz,
                HourClock::TwentyFour,
                RemindTime::default(),
            );
            let labels: Vec<&str> = opts.iter().map(|o| o.0.as_str()).collect();
            assert_eq!(
                labels,
                [
                    "In 20 minutes",
                    "In 1 hour",
                    "In 3 hours",
                    "Tomorrow at 9:00",
                    "Next week (Monday at 9:00)"
                ]
            );
            let t = now.timestamp();
            assert_eq!(opts[0].1 - t, 20 * MINUTE);
            assert_eq!(opts[2].1 - t, 3 * HOUR);
            let tomorrow = local(opts[3].1, tz);
            assert_eq!(tomorrow.date_naive(), now.date_naive().succ_opt().unwrap());
            assert_eq!(tomorrow.format("%H:%M").to_string(), "09:00");
            let monday = local(opts[4].1, tz);
            assert_eq!(monday.weekday(), Weekday::Mon, "from Dec {d}");
            assert_eq!(monday.format("%H:%M").to_string(), "09:00");
            let ahead = (monday.date_naive() - now.date_naive()).num_days();
            assert!((1..=7).contains(&ahead), "from Dec {d}: {ahead}");
        }
        // Across the spring change, 9:00 local stays 9:00.
        let sat = tz.with_ymd_and_hms(2027, 3, 27, 12, 0, 0).unwrap();
        let opts = remind_options(
            sat.timestamp(),
            tz,
            HourClock::TwentyFour,
            RemindTime::default(),
        );
        assert_eq!(local(opts[3].1, tz).format("%H:%M").to_string(), "09:00");
    }
}
