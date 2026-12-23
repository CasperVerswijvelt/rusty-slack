//! How things are written, as picked in Preferences, and the one time formatter.
//!
//! Only labels follow the pick: what is sent to Slack or to an app stays 24-hour.

use serde::{Deserialize, Serialize};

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

/// What every workspace's labels follow. Set with [`crate::Command::SetDisplay`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Display {
    pub clock: HourClock,
}

#[cfg(test)]
mod tests {
    use super::*;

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
