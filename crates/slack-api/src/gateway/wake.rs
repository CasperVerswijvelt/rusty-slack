//! Notices that the computer slept, and counts how long nothing was heard. In a sleep the clock
//! timers run on stands still (macOS, Linux) or runs on (Windows), and the wall clock can be
//! set: between two ticks, the one that ran further says how much time passed.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime};

use tokio::time::{Instant, Interval, MissedTickBehavior, interval_at};

/// The wall clock; a test passes its own.
pub type Wall = Arc<dyn Fn() -> SystemTime + Send + Sync>;

/// A tick this late: the computer slept. A clock set ahead or a stalled app looks the same and
/// costs one reconnect.
pub(super) const SLEPT: Duration = Duration::from_secs(30);

/// The time since Slack was last heard, in ms, to one tick of [`Wake`].
#[derive(Default)]
pub(super) struct Quiet(AtomicU64);

impl Quiet {
    /// Something arrived; returns how long it was quiet before.
    pub(super) fn heard(&self) -> Duration {
        Duration::from_millis(self.0.swap(0, Ordering::Relaxed))
    }

    fn passed(&self, time: Duration) {
        self.0.fetch_add(time.as_millis() as u64, Ordering::Relaxed);
    }
}

pub(super) struct Wake {
    wall: Wall,
    every: Duration,
    tick: Interval,
    seen: (Instant, SystemTime),
    quiet: Arc<Quiet>,
}

impl Wake {
    pub(super) fn new(wall: Wall, every: Duration, quiet: Arc<Quiet>) -> Self {
        let now = Instant::now();
        let mut tick = interval_at(now + every, every);
        tick.set_missed_tick_behavior(MissedTickBehavior::Delay);
        let seen = (now, wall());
        Self {
            wall,
            every,
            tick,
            seen,
            quiet,
        }
    }

    pub(super) fn wall(&self) -> SystemTime {
        (self.wall)()
    }

    /// Returns once the computer woke. Safe to drop and call again, but time spent outside it
    /// counts as sleep.
    pub(super) async fn woke(&mut self) {
        loop {
            self.tick.tick().await;
            let now = (Instant::now(), self.wall());
            // Fails when the clock was set back.
            let wall_ran = now.1.duration_since(self.seen.1).unwrap_or_default();
            let passed = wall_ran.max(now.0 - self.seen.0);
            self.seen = now;
            self.quiet.passed(passed);
            if passed.saturating_sub(self.every) >= SLEPT {
                return;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicI64;
    use tokio::time::{advance, timeout};

    const CHECK: Duration = Duration::from_secs(2);

    /// A wall clock that runs with the timers, and the seconds it was moved by.
    fn clock() -> (Wake, Arc<Quiet>, Arc<AtomicI64>) {
        let moved = Arc::new(AtomicI64::new(1_000_000));
        let (by, start) = (moved.clone(), Instant::now());
        let wall: Wall = Arc::new(move || {
            let by = Duration::from_secs(by.load(Ordering::Relaxed) as u64);
            SystemTime::UNIX_EPOCH + start.elapsed() + by
        });
        let quiet = Arc::new(Quiet::default());
        (Wake::new(wall, CHECK, quiet.clone()), quiet, moved)
    }

    async fn wakes(wake: &mut Wake) -> bool {
        timeout(Duration::from_secs(600), wake.woke()).await.is_ok()
    }

    fn near(told: Duration, secs: u64) -> bool {
        told.abs_diff(Duration::from_secs(secs)) <= CHECK * 2
    }

    /// The timers stood still in the sleep.
    #[tokio::test(start_paused = true)]
    async fn a_wall_clock_that_ran_ahead_is_a_wake() {
        let (mut wake, quiet, moved) = clock();
        assert!(!wakes(&mut wake).await, "awake");
        moved.fetch_add(20, Ordering::Relaxed);
        assert!(!wakes(&mut wake).await, "a small step");
        moved.fetch_sub(3_600, Ordering::Relaxed);
        assert!(!wakes(&mut wake).await, "set back");
        assert!(near(quiet.heard(), 1_820), "set back shortens nothing");
        moved.fetch_add(3_600, Ordering::Relaxed);
        // Dropped waits lose nothing.
        for _ in 0..3 {
            let _ = timeout(Duration::from_millis(500), wake.woke()).await;
        }
        assert!(timeout(CHECK, wake.woke()).await.is_ok());
        assert!(near(quiet.heard(), 3_600));
        assert!(!wakes(&mut wake).await, "told once");
    }

    /// The timers ran on in the sleep, as on Windows: both clocks jump and the tick is late.
    #[tokio::test(start_paused = true)]
    async fn a_late_tick_is_a_wake() {
        let (mut wake, quiet, _) = clock();
        advance(Duration::from_secs(20)).await;
        assert!(!wakes(&mut wake).await, "busy");
        advance(Duration::from_secs(3_600)).await;
        // A frame that waited in the socket through the sleep is read first.
        quiet.heard();
        assert!(timeout(CHECK, wake.woke()).await.is_ok());
        assert!(near(quiet.heard(), 3_600));
        assert!(!wakes(&mut wake).await, "told once");
    }

    /// A night of naps too short to be told: the silence adds up.
    #[tokio::test(start_paused = true)]
    async fn short_sleeps_add_up() {
        let (mut wake, quiet, moved) = clock();
        for _ in 0..40 {
            moved.fetch_add(25, Ordering::Relaxed);
            assert!(timeout(CHECK, wake.woke()).await.is_err());
        }
        assert!(quiet.heard() >= Duration::from_secs(1_000));
    }
}
