//! Notices that the computer slept. The clock timers run on stands still in a Mac's sleep, the
//! wall clock does not. Where it runs on (Windows), the unanswered pings notice instead.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use tokio::time::{Interval, MissedTickBehavior, interval_at};

/// The wall clock; a test passes its own.
pub type Wall = Arc<dyn Fn() -> SystemTime + Send + Sync>;

/// The wall clock ran this much ahead between two checks: the computer slept.
const SLEPT: Duration = Duration::from_secs(30);

pub(super) struct Wake {
    wall: Wall,
    tick: Interval,
    seen: (tokio::time::Instant, SystemTime),
}

impl Wake {
    pub(super) fn new(wall: Wall, every: Duration) -> Self {
        let now = tokio::time::Instant::now();
        let mut tick = interval_at(now + every, every);
        tick.set_missed_tick_behavior(MissedTickBehavior::Delay);
        let seen = (now, wall());
        Self { wall, tick, seen }
    }

    pub(super) fn wall(&self) -> SystemTime {
        (self.wall)()
    }

    /// Returns once the computer woke, with how long it slept. Safe to drop and call again.
    pub(super) async fn woke(&mut self) -> Duration {
        loop {
            self.tick.tick().await;
            let now = (tokio::time::Instant::now(), self.wall());
            let (ran, wall_ran) = (now.0 - self.seen.0, now.1.duration_since(self.seen.1));
            self.seen = now;
            let ahead = wall_ran.unwrap_or_default().saturating_sub(ran);
            if ahead >= SLEPT {
                return ahead;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicI64, Ordering};
    use tokio::time::{Instant, sleep, timeout};

    #[tokio::test(start_paused = true)]
    async fn only_a_wall_clock_that_ran_ahead_is_a_wake() {
        let slept = Arc::new(AtomicI64::new(0));
        let (extra, start) = (slept.clone(), Instant::now());
        let wall: Wall = Arc::new(move || {
            let ran = 1_000_000 + start.elapsed().as_secs() as i64;
            let now = ran + extra.load(Ordering::Relaxed);
            SystemTime::UNIX_EPOCH + Duration::from_secs(now as u64)
        });
        let mut wake = Wake::new(wall, Duration::from_secs(2));
        let quiet = Duration::from_secs(600);
        assert!(timeout(quiet, wake.woke()).await.is_err(), "awake");
        slept.fetch_add(20, Ordering::Relaxed);
        assert!(timeout(quiet, wake.woke()).await.is_err(), "a small step");
        slept.fetch_sub(3_600, Ordering::Relaxed);
        assert!(timeout(quiet, wake.woke()).await.is_err(), "set back");
        slept.fetch_add(3_600, Ordering::Relaxed);
        // Dropped waits lose nothing.
        for _ in 0..3 {
            let _ = timeout(Duration::from_millis(500), wake.woke()).await;
        }
        let told = timeout(Duration::from_secs(3), wake.woke()).await.unwrap();
        assert!(told >= Duration::from_secs(3_598), "{told:?}");
        sleep(Duration::from_secs(60)).await;
        assert!(timeout(quiet, wake.woke()).await.is_err(), "told once");
    }
}
