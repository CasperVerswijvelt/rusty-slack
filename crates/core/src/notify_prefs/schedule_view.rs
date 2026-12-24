//! The schedule editor's view data: what each select shows and its option rows, so the app
//! only draws them.

use super::schedule::{DayMode, DaySchedule, Days, DndSchedule, SCHEDULE_DAYS, half_hours};
use crate::display::HourClock;

/// One option row of a select.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Choice<V> {
    pub label: String,
    pub value: V,
    pub checked: bool,
}

/// What the first select of a custom day sets: a mode, or the hour the day's hours end at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DayFrom {
    Mode(DayMode),
    Time((u32, u32)),
}

/// A custom day's row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DayRowView {
    pub name: &'static str,
    pub from_label: String,
    pub from_options: Vec<Choice<DayFrom>>,
    /// The "to" select; only for a day with hours.
    pub to: Option<TimeSelect>,
}

/// A select of times of day.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TimeSelect {
    pub label: String,
    pub options: Vec<Choice<(u32, u32)>>,
}

/// The "from" and "to" selects of the same hours for every day or weekdays.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HoursView {
    pub from: TimeSelect,
    pub to: TimeSelect,
}

/// The whole schedule section below its title.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ScheduleView {
    pub days_label: String,
    /// Values are (enabled, days); "Any time" is (false, Every).
    pub days_options: Vec<Choice<(bool, Days)>>,
    /// The hours selects for Every day and Weekdays; `None` when off or custom.
    pub hours: Option<HoursView>,
    /// Weekdays: the note about the weekend shows.
    pub weekend_note: bool,
    /// The custom days; empty unless the schedule is on and custom.
    pub custom_days: Vec<DayRowView>,
}

/// A time of day as the selects name it: midnight at either end of the day.
pub fn time_label((h, m): (u32, u32), clock: HourClock) -> String {
    if m == 0 && (h == 0 || h == 24) {
        "Midnight".to_string()
    } else {
        clock.unpadded(h, m)
    }
}

/// The half hours as rows with `current` checked; a `current` off that grid is a checked row
/// of its own, in order.
fn time_options(current: (u32, u32), clock: HourClock) -> Vec<Choice<(u32, u32)>> {
    let norm = |t: (u32, u32)| if t == (24, 0) { (0, 0) } else { t };
    let cur = norm(current);
    let mut out: Vec<Choice<(u32, u32)>> = half_hours(clock)
        .into_iter()
        .map(|(h, m, label)| Choice {
            label,
            value: (h, m),
            checked: (h, m) == cur,
        })
        .collect();
    if !out.iter().any(|c| c.checked) {
        let at = out.iter().position(|c| c.value > cur).unwrap_or(out.len());
        out.insert(
            at,
            Choice {
                label: time_label(cur, clock),
                value: cur,
                checked: true,
            },
        );
    }
    out
}

fn time_select(current: (u32, u32), clock: HourClock) -> TimeSelect {
    TimeSelect {
        label: time_label(current, clock),
        options: time_options(current, clock),
    }
}

fn day_row(i: usize, d: &DaySchedule, clock: HourClock) -> DayRowView {
    let mode = |label: &str, to: DayMode| Choice {
        label: label.to_string(),
        value: DayFrom::Mode(to),
        checked: d.mode == to,
    };
    let mut from_options = vec![
        mode("None", DayMode::AllDay),
        mode("All day", DayMode::Disabled),
    ];
    let partial = d.mode == DayMode::Partial;
    let hours = time_select(d.end, clock);
    from_options.extend(hours.options.into_iter().map(|c| Choice {
        label: c.label,
        value: DayFrom::Time(c.value),
        checked: partial && c.checked,
    }));
    DayRowView {
        name: SCHEDULE_DAYS[i],
        from_label: match d.mode {
            DayMode::AllDay => "None".into(),
            DayMode::Disabled => "All day".into(),
            DayMode::Partial => hours.label,
        },
        from_options,
        to: partial.then(|| time_select(d.start, clock)),
    }
}

impl DndSchedule {
    /// What the schedule section draws. The "from" select holds the hour notifications come
    /// back (`end`), the "to" select the hour they stop (`start`).
    pub fn view(&self, clock: HourClock) -> ScheduleView {
        let cur = (self.enabled, self.days);
        let opt = |label: &str, value: (bool, Days)| Choice {
            label: label.to_string(),
            value,
            checked: cur == value || (!value.0 && !cur.0),
        };
        let days_label = match cur {
            (false, _) => "Any time",
            (true, Days::Every) => "Every day",
            (true, Days::Weekdays) => "Weekdays",
            (true, Days::Custom) => "Custom",
        };
        let hours = (self.enabled && self.days != Days::Custom).then(|| HoursView {
            from: time_select(self.end, clock),
            to: time_select(self.start, clock),
        });
        let custom = self.enabled && self.days == Days::Custom;
        ScheduleView {
            days_label: days_label.into(),
            days_options: vec![
                opt("Any time", (false, Days::Every)),
                opt("Every day", (true, Days::Every)),
                opt("Weekdays", (true, Days::Weekdays)),
                opt("Custom", (true, Days::Custom)),
            ],
            hours,
            weekend_note: self.enabled && self.days == Days::Weekdays,
            custom_days: if custom {
                self.week
                    .iter()
                    .enumerate()
                    .map(|(i, d)| day_row(i, d, clock))
                    .collect()
            } else {
                Vec::new()
            },
        }
    }
}
