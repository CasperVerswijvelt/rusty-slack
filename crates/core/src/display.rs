//! How things are written, as picked in Preferences, and the one time formatter.
//!
//! Only labels follow the pick: what is sent to Slack or to an app stays 24-hour.

use serde::{Deserialize, Serialize};
use slack_store::UserRecord;

/// The 12 or 24-hour clock.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HourClock {
    #[default]
    TwentyFour,
    Twelve,
}

impl HourClock {
    /// Rows and lists: "09:30", or "9:30 AM".
    pub fn padded(self, h: u32, m: u32) -> String {
        match self {
            HourClock::TwentyFour => format!("{h:02}:{m:02}"),
            HourClock::Twelve => twelve(h, m),
        }
    }

    /// A full date line: "16:28:05", or "4:28:05 PM".
    pub fn with_seconds(self, h: u32, m: u32, s: u32) -> String {
        match self {
            HourClock::TwentyFour => format!("{h:02}:{m:02}:{s:02}"),
            HourClock::Twelve => {
                let time = twelve(h, m);
                let (time, half) = time.split_at(time.len() - 3);
                format!("{time}:{s:02}{half}")
            }
        }
    }

    /// Pickers and sentences: "9:30", or "9:30 AM".
    pub fn unpadded(self, h: u32, m: u32) -> String {
        match self {
            HourClock::TwentyFour => format!("{h}:{m:02}"),
            HourClock::Twelve => twelve(h, m),
        }
    }
}

/// Midnight is "12:00 AM", noon "12:00 PM".
fn twelve(h: u32, m: u32) -> String {
    let half = if h % 24 < 12 { "AM" } else { "PM" };
    let h = match h % 12 {
        0 => 12,
        h => h,
    };
    format!("{h}:{m:02} {half}")
}

/// Which of a person's names they are called by.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NameForm {
    #[default]
    Display,
    Full,
}

impl NameForm {
    /// The name `u` is shown as: the picked one, else the other, else the handle. Empty when
    /// nothing is known.
    pub(crate) fn of(self, u: &UserRecord) -> &str {
        let (first, then) = match self {
            NameForm::Display => (&u.display_name, &u.real_name),
            NameForm::Full => (&u.real_name, &u.display_name),
        };
        [first, then, &u.name]
            .into_iter()
            .find(|s| !s.is_empty())
            .map_or("", |s| s.as_str())
    }
}

/// The line under `main`, the shown name of `u`: the real name, or the display name when
/// `main` already is the real one. Empty when that would say the same or nothing.
pub(crate) fn second_name<'a>(u: &'a UserRecord, main: &str) -> &'a str {
    let other = if u.real_name == main {
        &u.display_name
    } else {
        &u.real_name
    };
    if other == main { "" } else { other }
}

/// What every workspace's labels follow. Set with [`crate::Command::SetDisplay`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Display {
    pub clock: HourClock,
    pub names: NameForm,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_falls_back_and_the_second_line_never_repeats_it() {
        for (display, real, shown, full) in [
            (
                "ada",
                "Ada Lovelace",
                ("ada", "Ada Lovelace"),
                ("Ada Lovelace", "ada"),
            ),
            (
                "",
                "Ada Lovelace",
                ("Ada Lovelace", ""),
                ("Ada Lovelace", ""),
            ),
            ("ada", "", ("ada", ""), ("ada", "")),
            ("Ada", "Ada", ("Ada", ""), ("Ada", "")),
            ("", "", ("al", ""), ("al", "")),
        ] {
            let u = UserRecord {
                name: "al".into(),
                display_name: display.into(),
                real_name: real.into(),
                ..Default::default()
            };
            for (form, (main, second)) in [(NameForm::Display, shown), (NameForm::Full, full)] {
                assert_eq!(form.of(&u), main, "{display:?} {real:?} {form:?}");
                assert_eq!(
                    second_name(&u, main),
                    second,
                    "{display:?} {real:?} {form:?}"
                );
            }
        }
    }

    #[test]
    fn midnight_and_noon_in_both_clocks_and_paddings() {
        let (h24, h12) = (HourClock::TwentyFour, HourClock::Twelve);
        for (h, m, padded, unpadded, half) in [
            (0, 0, "00:00", "0:00", "12:00 AM"),
            (0, 5, "00:05", "0:05", "12:05 AM"),
            (9, 30, "09:30", "9:30", "9:30 AM"),
            (11, 59, "11:59", "11:59", "11:59 AM"),
            (12, 0, "12:00", "12:00", "12:00 PM"),
            (13, 5, "13:05", "13:05", "1:05 PM"),
            (23, 59, "23:59", "23:59", "11:59 PM"),
        ] {
            assert_eq!(h24.padded(h, m), padded);
            assert_eq!(h24.unpadded(h, m), unpadded);
            assert_eq!(h12.padded(h, m), half);
            assert_eq!(h12.unpadded(h, m), half);
        }
    }
}
