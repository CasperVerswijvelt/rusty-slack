//! The notification schedule (T10b): Slack's `dnd_*` prefs read leniently, written back as
//! `users.prefs.set` takes them, and whether they hold notifications at a time on the user's
//! wall clock.

use crate::display::HourClock;
use chrono::{Datelike, Timelike, Weekday};
use chrono_tz::Tz;
use serde_json::{Map, Value};

/// The day names of the per day prefs, Monday first, as [`DndSchedule::week`] is ordered.
const DAY_PREFS: [&str; 7] = [
    "monday",
    "tuesday",
    "wednesday",
    "thursday",
    "friday",
    "saturday",
    "sunday",
];

/// The custom rows' labels, Monday first.
pub const SCHEDULE_DAYS: [&str; 7] = [
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
    "Sunday",
];

/// Which days the schedule's hours apply to (`dnd_days`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Days {
    /// `everyday`: the same hours each day.
    #[default]
    Every,
    /// `weekdays`: the hours Monday to Friday, notifications held all of Saturday and Sunday.
    Weekdays,
    /// `custom`: each day by its [`DaySchedule`].
    Custom,
}

/// A custom day (`dnd_enabled_<day>`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum DayMode {
    /// `partial`: held outside the day's hours.
    #[default]
    Partial,
    /// `all_day`: held all day (the editor's "None").
    AllDay,
    /// `disabled`: never held that day.
    Disabled,
}

/// One custom day: held from `start` (`dnd_after_<day>`) to `end` (`dnd_before_<day>`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DaySchedule {
    pub mode: DayMode,
    pub start: (u32, u32),
    pub end: (u32, u32),
}

impl Default for DaySchedule {
    fn default() -> Self {
        DaySchedule {
            mode: DayMode::Partial,
            start: DEFAULT_START,
            end: DEFAULT_END,
        }
    }
}

const DEFAULT_START: (u32, u32) = (22, 0);
const DEFAULT_END: (u32, u32) = (8, 0);

/// The notification schedule. Notifications are held from `start` (`dnd_start_hour`) to `end`
/// (`dnd_end_hour`), crossing midnight when `start` is later; the editor's "Allow
/// notifications" range reads from `end` to `start`. Times are (hour, minute) on the user's
/// wall clock; (24, 0) is the end of the day.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DndSchedule {
    /// `dnd_enabled`.
    pub enabled: bool,
    pub days: Days,
    pub start: (u32, u32),
    pub end: (u32, u32),
    /// The custom days, Monday first; kept whatever `days` is, so the editor shows them again.
    pub week: [DaySchedule; 7],
}

impl Default for DndSchedule {
    fn default() -> Self {
        DndSchedule {
            enabled: false,
            days: Days::Every,
            start: DEFAULT_START,
            end: DEFAULT_END,
            week: [DaySchedule::default(); 7],
        }
    }
}

/// "H:MM" (or "HH:MM", or "H"), up to 24:00.
fn hour_of(v: &Value) -> Option<(u32, u32)> {
    let s = v.as_str()?.trim();
    let (h, m) = s.split_once(':').unwrap_or((s, "0"));
    let (h, m): (u32, u32) = (h.parse().ok()?, m.parse().ok()?);
    (m < 60 && (h < 24 || (h, m) == (24, 0))).then_some((h, m))
}

/// The saved form, 24-hour whatever clock the labels use.
fn hour_text((h, m): (u32, u32)) -> Value {
    Value::String(format!("{h}:{m:02}"))
}

fn flag(v: &Value) -> Option<bool> {
    match v {
        Value::Bool(b) => Some(*b),
        Value::Number(n) => n.as_f64().map(|n| n != 0.0),
        Value::String(s) => match s.trim() {
            "true" | "1" => Some(true),
            "false" | "0" | "" => Some(false),
            _ => None,
        },
        _ => None,
    }
}

/// Whether minute `t` of a day is inside the hold from `start` to `end`.
fn held(t: u32, start: (u32, u32), end: (u32, u32)) -> bool {
    let (a, b) = (start.0 * 60 + start.1, end.0 * 60 + end.1);
    match a.cmp(&b) {
        std::cmp::Ordering::Less => a <= t && t < b,
        std::cmp::Ordering::Greater => t >= a || t < b,
        std::cmp::Ordering::Equal => false,
    }
}

impl DndSchedule {
    /// The schedule in `prefs`; `None` when they hold no schedule pref.
    pub fn from_prefs(prefs: &Map<String, Value>) -> Option<Self> {
        let mut s = DndSchedule::default();
        let mut read = false;
        for (name, value) in prefs {
            read |= s.apply(name, value);
        }
        read.then_some(s)
    }

    /// Takes schedule pref `name`; whether it is one and was readable. An unreadable value
    /// changes nothing.
    pub fn apply(&mut self, name: &str, value: &Value) -> bool {
        match name {
            "dnd_enabled" => flag(value).map(|b| self.enabled = b).is_some(),
            "dnd_start_hour" => hour_of(value).map(|t| self.start = t).is_some(),
            "dnd_end_hour" => hour_of(value).map(|t| self.end = t).is_some(),
            "dnd_days" => {
                let days = match value.as_str().map(str::trim) {
                    Some("everyday" | "every_day") => Days::Every,
                    Some("weekdays") => Days::Weekdays,
                    Some("custom") => Days::Custom,
                    _ => return false,
                };
                self.days = days;
                true
            }
            _ => self.apply_day(name, value).is_some(),
        }
    }

    fn apply_day(&mut self, name: &str, value: &Value) -> Option<()> {
        let rest = name.strip_prefix("dnd_")?;
        let (field, day) = rest.split_once('_')?;
        let i = DAY_PREFS.iter().position(|d| *d == day)?;
        let d = &mut self.week[i];
        match field {
            "enabled" => {
                d.mode = match value.as_str()?.trim() {
                    "partial" => DayMode::Partial,
                    "all_day" => DayMode::AllDay,
                    "disabled" => DayMode::Disabled,
                    _ => return None,
                }
            }
            "after" => d.start = hour_of(value)?,
            "before" => d.end = hour_of(value)?,
            _ => return None,
        }
        Some(())
    }

    /// Every schedule pref as `users.prefs.set` takes them (the multi form), custom days
    /// included.
    pub fn to_prefs(&self) -> Map<String, Value> {
        let mut out = Map::new();
        out.insert("dnd_enabled".into(), Value::Bool(self.enabled));
        out.insert("dnd_start_hour".into(), hour_text(self.start));
        out.insert("dnd_end_hour".into(), hour_text(self.end));
        let days = match self.days {
            Days::Every => "everyday",
            Days::Weekdays => "weekdays",
            Days::Custom => "custom",
        };
        out.insert("dnd_days".into(), days.into());
        for (day, d) in DAY_PREFS.iter().zip(&self.week) {
            let mode = match d.mode {
                DayMode::Partial => "partial",
                DayMode::AllDay => "all_day",
                DayMode::Disabled => "disabled",
            };
            out.insert(format!("dnd_enabled_{day}"), mode.into());
            out.insert(format!("dnd_after_{day}"), hour_text(d.start));
            out.insert(format!("dnd_before_{day}"), hour_text(d.end));
        }
        out
    }

    /// Whether the schedule holds notifications at `now` (unix seconds), read on the wall
    /// clock of `tz`, so a clock change moves the hold with it.
    pub fn active(&self, now: i64, tz: Tz) -> bool {
        if !self.enabled {
            return false;
        }
        let local = crate::schedule::local(now, tz);
        let t = local.hour() * 60 + local.minute();
        let day = local.weekday().num_days_from_monday() as usize;
        match self.days {
            Days::Every => held(t, self.start, self.end),
            Days::Weekdays => day >= 5 || held(t, self.start, self.end),
            Days::Custom => {
                let d = &self.week[day];
                match d.mode {
                    DayMode::AllDay => true,
                    DayMode::Disabled => false,
                    DayMode::Partial => held(t, d.start, d.end),
                }
            }
        }
    }

    /// When notifications come back on `day` by the schedule: the day's own end for a custom
    /// partial day, else the schedule's end. `None` when the schedule is off.
    pub(crate) fn resume_on(&self, day: Weekday) -> Option<(u32, u32)> {
        if !self.enabled {
            return None;
        }
        let d = &self.week[day.num_days_from_monday() as usize];
        Some(match (self.days, d.mode) {
            (Days::Custom, DayMode::Partial) => d.end,
            _ => self.end,
        })
    }
}

/// The schedule editor's times: every half hour, midnight first, as (hour, minute, label).
pub fn half_hours(clock: HourClock) -> Vec<(u32, u32, String)> {
    (0..48)
        .map(|n| {
            let (h, m) = (n / 2, (n % 2) * 30);
            let label = if n == 0 {
                "Midnight".to_string()
            } else {
                clock.unpadded(h, m)
            };
            (h, m, label)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_hours_are_24_hour() {
        let mut s = DndSchedule {
            start: (24, 0),
            end: (0, 0),
            ..DndSchedule::default()
        };
        s.week[0].start = (13, 30);
        s.week[0].end = (12, 0);
        let p = s.to_prefs();
        let text = |k: &str| p[k].as_str().unwrap().to_string();
        assert_eq!(text("dnd_start_hour"), "24:00");
        assert_eq!(text("dnd_end_hour"), "0:00");
        assert_eq!(text("dnd_after_monday"), "13:30");
        assert_eq!(text("dnd_before_monday"), "12:00");
    }
}
