//! How far this computer's clock is from Slack's, from the `Date` of Slack's answers. Kept in
//! memory only.

use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};
use std::time::{Duration, SystemTime};

use reqwest::header::{DATE, HeaderMap};

/// A smaller difference counts as none: `Date` has whole seconds and the answer took a while.
pub const CLOCK_TOLERANCE: i64 = 5;
/// An answer that took longer says too little about the time now.
const MAX_TRIP: Duration = Duration::from_secs(3);

/// The clock of one signed-in client. Clones share it.
#[derive(Clone, Default)]
pub(crate) struct Clock(Arc<AtomicI64>);

impl Clock {
    /// Seconds Slack's clock is ahead of this computer's; negative when it is behind.
    pub(crate) fn offset(&self) -> i64 {
        self.0.load(Ordering::Relaxed)
    }

    /// Takes the time from an answer that arrived at `now`, `trip` after its request. The last
    /// answer wins: the user may set the clock right.
    pub(crate) fn read(&self, headers: &HeaderMap, now: SystemTime, trip: Duration) {
        if trip > MAX_TRIP {
            return;
        }
        let date = headers.get(DATE).and_then(|v| v.to_str().ok());
        let Some(slack) = date.and_then(|d| httpdate::parse_http_date(d).ok()) else {
            return;
        };
        let ahead = match slack.duration_since(now) {
            Ok(d) => d.as_secs() as i64,
            Err(e) => -(e.duration().as_secs() as i64),
        };
        let offset = if ahead.abs() < CLOCK_TOLERANCE {
            0
        } else {
            ahead
        };
        self.0.store(offset, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use reqwest::header::HeaderValue;

    fn answer(slack: u64) -> HeaderMap {
        let date = SystemTime::UNIX_EPOCH + Duration::from_secs(slack);
        let date = HeaderValue::from_str(&httpdate::fmt_http_date(date)).unwrap();
        HeaderMap::from_iter([(DATE, date)])
    }

    #[test]
    fn the_offset_follows_the_last_quick_answer() {
        let clock = Clock::default();
        let read = |slack: u64, here: u64, trip: u64| {
            let now = SystemTime::UNIX_EPOCH + Duration::from_secs(here);
            clock.read(&answer(slack), now, Duration::from_secs(trip));
            clock.offset()
        };
        assert_eq!(read(1_800_000_000, 1_799_999_100, 0), 900);
        assert_eq!(read(1_800_000_000, 1_800_000_900, 0), -900);
        assert_eq!(
            read(1_800_000_000, 1_700_000_000, 20),
            -900,
            "a slow answer"
        );
        assert_eq!(read(1_800_000_000, 1_800_000_003, 0), 0, "a few seconds");
        clock.read(&answer(5_000), SystemTime::UNIX_EPOCH, Duration::ZERO);
        clock.read(&HeaderMap::new(), SystemTime::UNIX_EPOCH, Duration::ZERO);
        assert_eq!(
            clock.offset(),
            5_000,
            "an answer without a date says nothing"
        );
    }
}
