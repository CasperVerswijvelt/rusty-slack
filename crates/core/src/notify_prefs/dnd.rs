//! Do Not Disturb state (T10b): the snooze from `dnd.info`, `dnd.setSnooze` and
//! `dnd_updated`, the schedule from the prefs, whether notifications are held, and the pause
//! menu (D11).

use super::schedule::DndSchedule;
use crate::model::Model;
use chrono::{Datelike, Duration, Timelike, Weekday};
use chrono_tz::Tz;
use slack_api::DndInfo;

/// When the pause rows end without a schedule: 09:00.
const MORNING: (u32, u32) = (9, 0);

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DndState {
    /// The end of the snooze (unix seconds); `None` when off or indefinite.
    pub snooze_until: Option<i64>,
    /// A snooze with no end.
    pub snooze_indefinite: bool,
    /// The schedule prefs; `None` until one was read.
    pub schedule: Option<DndSchedule>,
    /// `dnd.info`'s next scheduled hold (start, end) while its schedule is on; decides only
    /// while [`Self::schedule`] is unread.
    pub next_window: Option<(i64, i64)>,
}

/// A row of the Pause notifications menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PauseOption {
    pub label: String,
    /// When the pause ends (unix seconds); `None` for Custom, which opens the date and time
    /// modal.
    pub until: Option<i64>,
}

/// The profile menu's Notifications entry.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DndMenu {
    /// "Notifications paused until 14:30" while snoozed: the menu offers Resume notifications.
    pub paused_until_label: Option<String>,
    pub options: Vec<PauseOption>,
}

impl DndState {
    /// Takes a whole status: `dnd.info` or `dnd_updated`.
    pub fn take_info(&mut self, info: &DndInfo) {
        self.take_snooze(info);
        self.next_window = match (info.dnd_enabled, info.next_start, info.next_end) {
            (true, Some(start), Some(end)) => Some((start, end)),
            _ => None,
        };
    }

    /// Takes the snooze fields; a snooze on without an end has none.
    pub(crate) fn take_snooze(&mut self, info: &DndInfo) {
        self.snooze_until = info.snooze_end.filter(|_| info.snooze_enabled);
        self.snooze_indefinite = info.snooze_enabled && info.snooze_end.is_none();
    }

    /// A snooze holds notifications at `now`.
    pub fn snoozed(&self, now: i64) -> bool {
        self.snooze_indefinite || self.snooze_until.is_some_and(|t| t > now)
    }

    /// Whether notifications are held at `now`: a snooze, else the schedule in `tz` (the
    /// user's zone), else `dnd.info`'s window while the schedule is unread.
    pub fn active(&self, now: i64, tz: Tz) -> bool {
        self.snoozed(now)
            || match &self.schedule {
                Some(s) => s.active(now, tz),
                None => self.next_window.is_some_and(|(a, b)| a <= now && now < b),
            }
    }

    /// "Notifications paused until 14:30" (later: "until tomorrow at 9:00", "until Monday at
    /// 9:00", "until Jun 24 at 9:00"), "Notifications paused" without an end; `None` unless
    /// snoozed.
    pub fn paused_label(&self, now: i64, tz: Tz) -> Option<String> {
        if !self.snoozed(now) {
            return None;
        }
        let Some(until) = self.snooze_until.filter(|_| !self.snooze_indefinite) else {
            return Some("Notifications paused".into());
        };
        let (end, today) = (
            crate::schedule::local(until, tz),
            crate::schedule::local(now, tz).date_naive(),
        );
        let clock = crate::schedule::clock(end.hour(), end.minute());
        let when = match (end.date_naive() - today).num_days() {
            0 => clock,
            1 => format!("tomorrow at {clock}"),
            2..7 => format!("{} at {clock}", end.format("%A")),
            _ => format!("{} at {clock}", end.format("%b %-d")),
        };
        Some(format!("Notifications paused until {when}"))
    }

    pub fn menu(&self, now: i64, tz: Tz) -> DndMenu {
        DndMenu {
            paused_until_label: self.paused_label(now, tz),
            options: pause_options(now, tz, self.schedule.as_ref()),
        }
    }
}

/// `date` at `(h, m)` in `tz`; a time a clock change skips moves an hour on.
fn at(date: chrono::NaiveDate, (h, m): (u32, u32), tz: Tz) -> Option<i64> {
    let (date, h) = if h >= 24 {
        (date + Duration::days(1), 0)
    } else {
        (date, h)
    };
    crate::schedule::at(date, h, m, tz).or_else(|| crate::schedule::at(date, h + 1, m, tz))
}

/// The Pause notifications rows at `now` (D11): 30 minutes, 1 hour, 2 hours, Until tomorrow
/// (when the schedule lets notifications back that day, else 9:00), Until next week (Monday
/// at that time; a week on from a Monday), Custom.
pub fn pause_options(now: i64, tz: Tz, schedule: Option<&DndSchedule>) -> Vec<PauseOption> {
    let today = crate::schedule::local(now, tz).date_naive();
    let resume = |day: Weekday| schedule.and_then(|s| s.resume_on(day)).unwrap_or(MORNING);
    let tomorrow = today + Duration::days(1);
    let monday = today + Duration::days(7 - i64::from(today.weekday().num_days_from_monday()));
    let mut out: Vec<PauseOption> = [(30, "30 minutes"), (60, "1 hour"), (120, "2 hours")]
        .into_iter()
        .map(|(min, label)| PauseOption {
            label: label.into(),
            until: Some(now + min * 60),
        })
        .collect();
    for (label, date) in [("Until tomorrow", tomorrow), ("Until next week", monday)] {
        if let Some(until) = at(date, resume(date.weekday()), tz) {
            out.push(PauseOption {
                label: label.into(),
                until: Some(until),
            });
        }
    }
    out.push(PauseOption {
        label: "Custom".into(),
        until: None,
    });
    out
}

/// The minutes `dnd.setSnooze` takes for a pause from `now` to `until`: rounded up, at
/// least one.
pub fn snooze_minutes(now: i64, until: i64) -> u32 {
    let secs = (until - now).max(1);
    u32::try_from((secs + 59) / 60).unwrap_or(u32::MAX)
}

impl Model {
    /// The signed-in user's zone: their Slack `tz`, else `fallback`.
    pub(crate) fn self_tz(&self, fallback: Tz) -> Tz {
        self.self_id
            .as_deref()
            .and_then(|me| self.users.get(me))
            .map_or(fallback, |u| crate::status::user_tz(u, fallback))
    }
}

/// Whether Do Not Disturb holds notifications at `now`, in the user's zone (else `fallback`).
pub(crate) fn dnd_active(m: &Model, now: i64, fallback: Tz) -> bool {
    m.dnd.active(now, m.self_tz(fallback))
}
