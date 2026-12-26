//! Do Not Disturb state (T10b): the snooze from `dnd.info`, `dnd.setSnooze` and
//! `dnd_updated`, the schedule from the prefs, whether notifications are held, and the pause
//! menu (D11).

use super::schedule::DndSchedule;
use crate::day_chip::short_date;
use crate::display::HourClock;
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
    /// Slack said what is paused, in `dnd.info`, an event or an answer, on this connection. A
    /// break or a refused change ends that.
    pub known: bool,
}

/// How long a pause lasts. The end is worked out when the command is handled, so a row of a
/// view published long ago still pauses from the moment it is clicked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PauseFor {
    Minutes(u32),
    UntilTomorrow,
    UntilNextWeek,
    /// A time chosen in the date and time modal (unix seconds).
    At(i64),
}

/// How long a temporary mute lasts, as [`PauseFor`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TempMuteFor {
    OneHour,
    UntilTomorrow,
    /// An end in unix seconds; 0 ends the mute.
    At(i64),
}

impl TempMuteFor {
    /// The end at `now` (unix seconds).
    pub fn resolve(self, now: i64, tz: Tz, schedule: Option<&DndSchedule>) -> Option<i64> {
        match self {
            Self::OneHour => PauseFor::Minutes(60),
            Self::UntilTomorrow => PauseFor::UntilTomorrow,
            Self::At(t) => PauseFor::At(t),
        }
        .resolve(now, tz, schedule)
    }
}

impl PauseFor {
    /// The end at `now` (unix seconds); `None` when the day has no time to end on.
    pub fn resolve(self, now: i64, tz: Tz, schedule: Option<&DndSchedule>) -> Option<i64> {
        let today = crate::schedule::local(now, tz).date_naive();
        let resume = |day: Weekday| schedule.and_then(|s| s.resume_on(day)).unwrap_or(MORNING);
        let on = |date: chrono::NaiveDate| at(date, resume(date.weekday()), tz);
        match self {
            Self::Minutes(m) => Some(now + i64::from(m) * 60),
            Self::UntilTomorrow => on(today + Duration::days(1)),
            Self::UntilNextWeek => {
                on(today + Duration::days(7 - i64::from(today.weekday().num_days_from_monday())))
            }
            Self::At(t) => Some(t),
        }
    }
}

/// A row of the Pause notifications menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PauseOption {
    pub label: String,
    /// What the row pauses for; `None` for Custom, which opens the date and time modal.
    pub kind: Option<PauseFor>,
}

/// A row of the bell's "Temporarily mute" list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TempMuteOption {
    pub label: String,
    pub kind: TempMuteFor,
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
        self.known = true;
        (self.snooze_until, self.snooze_indefinite) = snooze_of(info);
        self.next_window = match (info.dnd_enabled, info.next_start, info.next_end) {
            (true, Some(start), Some(end)) => Some((start, end)),
            _ => None,
        };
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
    pub fn paused_label(&self, now: i64, tz: Tz, clock: HourClock) -> Option<String> {
        if !self.snoozed(now) {
            return None;
        }
        let Some(until) = self.snooze_until.filter(|_| !self.snooze_indefinite) else {
            return Some("Notifications paused".into());
        };
        let when = pause_end(until, now, tz, clock);
        Some(format!("Notifications paused until {when}"))
    }

    pub fn menu(&self, now: i64, tz: Tz, clock: HourClock) -> DndMenu {
        DndMenu {
            paused_until_label: self.paused_label(now, tz, clock),
            options: pause_options(now, tz, self.schedule.as_ref()),
        }
    }
}

/// The end of a pause as a label says it: "14:30", "tomorrow at 9:00", "Monday at 9:00",
/// "Jun 24 at 9:00".
pub(crate) fn pause_end(until: i64, now: i64, tz: Tz, clock: HourClock) -> String {
    let (end, today) = (
        crate::schedule::local(until, tz),
        crate::schedule::local(now, tz).date_naive(),
    );
    let clock = clock.unpadded(end.hour(), end.minute());
    match (end.date_naive() - today).num_days() {
        0 => clock,
        1 => format!("tomorrow at {clock}"),
        2..7 => format!("{} at {clock}", end.format("%A")),
        _ => format!("{} at {clock}", short_date(end.date_naive())),
    }
}

/// [`DndState::snooze_until`] and [`DndState::snooze_indefinite`] as `info` has them.
pub(crate) fn snooze_of(info: &DndInfo) -> (Option<i64>, bool) {
    let on = info.snooze_enabled;
    (
        info.snooze_end.filter(|_| on),
        on && info.snooze_end.is_none(),
    )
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
    let rows = [
        ("30 minutes", PauseFor::Minutes(30)),
        ("1 hour", PauseFor::Minutes(60)),
        ("2 hours", PauseFor::Minutes(120)),
        ("Until tomorrow", PauseFor::UntilTomorrow),
        ("Until next week", PauseFor::UntilNextWeek),
    ];
    let mut out: Vec<PauseOption> = rows
        .into_iter()
        .filter(|(_, k)| k.resolve(now, tz, schedule).is_some())
        .map(|(label, k)| PauseOption {
            label: label.into(),
            kind: Some(k),
        })
        .collect();
    out.push(PauseOption {
        label: "Custom".into(),
        kind: None,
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
