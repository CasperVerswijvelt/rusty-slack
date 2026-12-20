//! Rate limits shared by every slack-live process of one install, kept in
//! `<data dir>/slack-live/`: a lock file serialises calls, `pace.json` holds the last call time,
//! a "rate limited until" time from Slack's `Retry-After`, and the day's call count.

use crate::runner::Failure;
use serde_json::{Value, json};
use std::fs::{self, File, OpenOptions};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Default gap between two calls from any process: about three a second at most.
pub const DEFAULT_GAP: Duration = Duration::from_millis(350);
/// Default calls per UTC day, over every process.
pub const DEFAULT_BUDGET: u64 = 500;
const DAY_MS: u64 = 86_400_000;

#[derive(Debug, Clone)]
pub struct Pacer {
    dir: PathBuf,
    gap: Duration,
    budget: u64,
}

/// An admitted call. Holds the pace lock until dropped, so no other process admits a call
/// before this one is sent.
#[must_use = "drop the guard only after the call is sent"]
#[derive(Debug)]
pub struct Admitted {
    _lock: File,
}

#[derive(Debug, Default, Clone, Copy)]
struct State {
    last_call_ms: u64,
    limited_until_ms: u64,
    day: u64,
    count: u64,
}

impl State {
    fn read(path: &Path) -> Self {
        let Ok(v) = fs::read(path).map(|b| serde_json::from_slice::<Value>(&b)) else {
            return Self::default();
        };
        let v = v.unwrap_or(Value::Null);
        let n = |k: &str| v[k].as_u64().unwrap_or(0);
        Self {
            last_call_ms: n("last_call_ms"),
            limited_until_ms: n("limited_until_ms"),
            day: n("day"),
            count: n("count"),
        }
    }

    fn write(&self, path: &Path) -> std::io::Result<()> {
        let tmp = path.with_extension("json.tmp");
        let v = json!({"last_call_ms": self.last_call_ms, "limited_until_ms": self.limited_until_ms,
            "day": self.day, "count": self.count});
        fs::write(&tmp, v.to_string())?;
        fs::rename(&tmp, path)
    }
}

/// The current time rounded up to the millisecond, for the call stamp: rounded down it could
/// lie up to 1 ms before the call and let the next one start that much early.
fn now_ms_up() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos().div_ceil(1_000_000) as u64)
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

fn local(error: &str) -> Failure {
    Failure::Api {
        error: error.into(),
        retry_after: None,
    }
}

impl Pacer {
    /// `dir` is `<data dir>/slack-live`; it is created on first use.
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self {
            dir: dir.into(),
            gap: DEFAULT_GAP,
            budget: DEFAULT_BUDGET,
        }
    }

    pub fn with_gap(mut self, gap: Duration) -> Self {
        self.gap = gap;
        self
    }

    pub fn with_budget(mut self, budget: u64) -> Self {
        self.budget = budget;
        self
    }

    fn state_path(&self) -> PathBuf {
        self.dir.join("pace.json")
    }

    /// Opens and locks the lock file; the lock lasts until the file is closed.
    fn lock(&self) -> Result<File, Failure> {
        fs::create_dir_all(&self.dir).map_err(|_| local("pace_state_unwritable"))?;
        let lock: File = OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(self.dir.join("pace.lock"))
            .map_err(|_| local("pace_lock_unavailable"))?;
        lock.lock().map_err(|_| local("pace_lock_unavailable"))?;
        Ok(lock)
    }

    /// Runs `f` on the state under `lock`, then writes the state back.
    fn update<T>(&self, f: impl FnOnce(&mut State) -> T) -> Result<T, Failure> {
        let path = self.state_path();
        let mut state = State::read(&path);
        let out = f(&mut state);
        state
            .write(&path)
            .map_err(|_| local("pace_state_unwritable"))?;
        Ok(out)
    }

    /// Holds the lock file while `f` runs on the state, then writes the state back.
    fn locked<T>(&self, f: impl FnOnce(&mut State) -> T) -> Result<T, Failure> {
        let _lock = self.lock()?;
        self.update(f)
    }

    /// Refuses when Slack's last `Retry-After` has not passed or the day's budget is spent.
    /// Counts nothing; the CLI runs it before reading the session.
    pub fn check(&self) -> Result<(), Failure> {
        let s = State::read(&self.state_path());
        self.blocked(&s, now_ms()).map_or(Ok(()), Err)
    }

    fn blocked(&self, s: &State, now: u64) -> Option<Failure> {
        if now < s.limited_until_ms {
            return Some(Failure::Api {
                error: "rate_limited_until".into(),
                retry_after: Some((s.limited_until_ms - now).div_ceil(1000)),
            });
        }
        if s.day == now / DAY_MS && s.count >= self.budget {
            return Some(local("daily_budget_spent"));
        }
        None
    }

    /// Admits one call: waits (holding the lock, so other processes queue) until `gap` has
    /// passed since the last call of any process, and counts it against the day's budget.
    /// The returned guard keeps the lock: hold it through the send, and drop it before
    /// [`Pacer::limited`], which takes the same lock.
    pub async fn admit(&self) -> Result<Admitted, Failure> {
        let this = self.clone();
        tokio::task::spawn_blocking(move || {
            let lock = this.lock()?;
            this.update(|s| {
                if let Some(f) = this.blocked(s, now_ms()) {
                    return Err(f);
                }
                // A stamp in the future means the wall clock stepped back: count it as now,
                // so the call waits one gap at most.
                let last = s.last_call_ms.min(now_ms_up());
                let next = last + this.gap.as_millis() as u64;
                let now = now_ms();
                if next > now {
                    std::thread::sleep(Duration::from_millis(next - now));
                }
                let now = now_ms();
                if s.day != now / DAY_MS {
                    s.day = now / DAY_MS;
                    s.count = 0;
                }
                s.count += 1;
                s.last_call_ms = now_ms_up();
                Ok(())
            })??;
            Ok(Admitted { _lock: lock })
        })
        .await
        .map_err(|_| local("pace_failed"))?
    }

    /// Records Slack's `Retry-After` (at least a second): every process refuses calls until it
    /// has passed. Returns how long from now that is.
    pub fn limited(&self, retry_after: Duration) -> Duration {
        let wait = retry_after.max(Duration::from_secs(1));
        let until = now_ms() + wait.as_millis() as u64;
        let until = self
            .locked(|s| {
                s.limited_until_ms = s.limited_until_ms.max(until);
                s.limited_until_ms
            })
            .unwrap_or(until);
        Duration::from_millis(until.saturating_sub(now_ms()) + 1)
    }

    /// Calls counted today.
    pub fn count_today(&self) -> u64 {
        let s = State::read(&self.state_path());
        if s.day == now_ms() / DAY_MS {
            s.count
        } else {
            0
        }
    }
}
