//! What a rate limit (429) means for the calls after it. One pause per method, shared by every
//! clone of a client: the calls of that method wait for its end and then go one by one, so a
//! burst that hits the limit does not hit it again.

use std::collections::{HashMap, VecDeque};
use std::future::Future;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use reqwest::header::{DATE, HeaderMap, RETRY_AFTER};
use tokio::sync::{OwnedMutexGuard, oneshot};
use tokio::time::{Instant, sleep_until};

use crate::error::{Error, MediaError};

/// The first wait when Slack names none; each further miss doubles it.
const FIRST_WAIT: Duration = Duration::from_secs(1);
const MAX_BACKOFF: Duration = Duration::from_secs(30);
/// A pause is never remembered longer, whatever Slack asks.
pub(crate) const MAX_PAUSE: Duration = Duration::from_secs(60 * 60);
/// Calls sent together are refused a moment apart, and each refusal moves the pause's end: this
/// much more is waited past the cap.
const APART: Duration = Duration::from_secs(1);
/// A limit this long after the last pause starts at [`FIRST_WAIT`] again.
const FORGET: Duration = Duration::from_secs(60);

/// The wait an answer asks for: whole seconds, or a date against the answer's own `Date`.
/// Zero when missing or not understood; [`Limits`] makes a wait of that.
pub(crate) fn retry_after(headers: &HeaderMap) -> Duration {
    let text = |name| {
        headers
            .get(name)
            .and_then(|v| v.to_str().ok())
            .map(str::trim)
    };
    let Some(asked) = text(RETRY_AFTER) else {
        return Duration::ZERO;
    };
    if !asked.is_empty() && asked.bytes().all(|b| b.is_ascii_digit()) {
        // Only too many digits fail here.
        return Duration::from_secs(asked.parse().unwrap_or(u64::MAX));
    }
    let date = |s: &str| httpdate::parse_http_date(s).ok();
    match (date(asked), text(DATE).and_then(date)) {
        (Some(until), Some(now)) => until.duration_since(now).unwrap_or_default(),
        _ => Duration::ZERO,
    }
}

/// An error that can say "rate limited".
pub(crate) trait Limited {
    fn limited(retry_after: Duration) -> Self;
    fn asked(&self) -> Option<Duration>;
}

impl Limited for Error {
    fn limited(retry_after: Duration) -> Self {
        Self::RateLimited { retry_after }
    }
    fn asked(&self) -> Option<Duration> {
        match self {
            Self::RateLimited { retry_after } => Some(*retry_after),
            _ => None,
        }
    }
}

impl Limited for MediaError {
    fn limited(retry_after: Duration) -> Self {
        Self::RateLimited { retry_after }
    }
    fn asked(&self) -> Option<Duration> {
        match self {
            Self::RateLimited { retry_after } => Some(*retry_after),
            _ => None,
        }
    }
}

/// Reads a person waits for on screen: after a pause the last one asked goes first. The rest
/// keeps its order.
fn newest_first(key: &str) -> bool {
    key.starts_with("media/")
        || matches!(
            key,
            "conversations.history" | "conversations.replies" | "conversations.info" | "users.info"
        )
}

/// The pauses of one signed-in client. Clones share them.
#[derive(Clone, Default)]
pub(crate) struct Limits(Arc<Shared>);

#[derive(Default)]
struct Shared {
    lanes: Mutex<HashMap<String, Arc<Lane>>>,
    posts: Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
}

impl Limits {
    fn lane(&self, key: &str) -> Arc<Lane> {
        let mut lanes = lock(&self.0.lanes);
        if let Some(lane) = lanes.get(key) {
            return lane.clone();
        }
        let lane = Arc::new(Lane {
            newest_first: newest_first(key),
            state: Mutex::default(),
        });
        lanes.insert(key.to_owned(), lane.clone());
        lane
    }

    /// Sends, and again after each rate limit as long as the waits add up to at most `cap`;
    /// a longer one fails at once with the time left. The calls' own time does not count. A
    /// `cap` of zero sends once and remembers nothing.
    pub(crate) async fn run<T, E, F>(
        &self,
        key: &str,
        cap: Duration,
        send: impl Fn() -> F,
    ) -> Result<T, E>
    where
        E: Limited,
        F: Future<Output = Result<T, E>>,
    {
        if cap.is_zero() {
            return plain(send().await);
        }
        let lane = self.lane(key);
        let mut may_wait = cap;
        let mut turn = None;
        loop {
            let now = Instant::now();
            let pause = lane.pause().map(|until| (until, until - now));
            if let Some((_, left)) = pause.filter(|(_, left)| *left > may_wait.max(APART)) {
                return Err(E::limited(left));
            }
            if turn.is_none() && lane.held() {
                turn = Some(Lane::turn(&lane).await);
                may_wait = may_wait.saturating_sub(now.elapsed());
                continue;
            }
            if let Some((until, left)) = pause {
                sleep_until(until).await;
                may_wait = may_wait.saturating_sub(left);
                continue;
            }
            let answer = send().await;
            let Some(asked) = answer.as_ref().err().and_then(Limited::asked) else {
                if turn.is_some() {
                    lane.state().misses = 0;
                }
                return answer;
            };
            let left = lane.hit(asked);
            if left > may_wait {
                return Err(E::limited(left));
            }
        }
    }

    /// Sends once, never again, for what must not run twice or cannot be sent twice. Fails at
    /// once during a pause.
    pub(crate) async fn once<T, E: Limited>(
        &self,
        key: &str,
        cap: Duration,
        send: impl Future<Output = Result<T, E>>,
    ) -> Result<T, E> {
        if cap.is_zero() {
            return plain(send.await);
        }
        let lane = self.lane(key);
        if let Some(until) = lane.pause() {
            return Err(E::limited(until - Instant::now()));
        }
        let answer = send.await;
        match answer.as_ref().err().and_then(Limited::asked) {
            Some(asked) => Err(E::limited(lane.hit(asked))),
            None => answer,
        }
    }

    /// Held while a message is posted to `channel`: the next one waits, so a rate limited post
    /// is not overtaken.
    pub(crate) async fn post_turn(&self, channel: &str) -> OwnedMutexGuard<()> {
        let turn = lock(&self.0.posts)
            .entry(channel.to_owned())
            .or_default()
            .clone();
        turn.lock_owned().await
    }
}

/// `answer` with a usable wait.
fn plain<T, E: Limited>(answer: Result<T, E>) -> Result<T, E> {
    answer.map_err(|e| match e.asked() {
        Some(asked) => E::limited(asked.clamp(FIRST_WAIT, MAX_PAUSE)),
        None => e,
    })
}

/// One method.
struct Lane {
    newest_first: bool,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    until: Option<Instant>,
    /// Pauses in a row.
    misses: u32,
    /// A call has the turn.
    busy: bool,
    waiting: VecDeque<oneshot::Sender<Turn>>,
}

impl Lane {
    fn state(&self) -> MutexGuard<'_, State> {
        lock(&self.state)
    }

    /// The end of the running pause.
    fn pause(&self) -> Option<Instant> {
        self.state().until.filter(|until| *until > Instant::now())
    }

    /// Whether a call must take a turn: a pause runs, or the calls it held are still going out.
    fn held(&self) -> bool {
        self.state().busy || self.pause().is_some()
    }

    /// Slack refused a call: starts or prolongs the pause, and says how long it is from now.
    fn hit(&self, asked: Duration) -> Duration {
        let now = Instant::now();
        let mut s = self.state();
        let left = s.until.map_or(Duration::ZERO, |until| until - now);
        if left.is_zero() {
            if s.until.is_none_or(|until| now > until + FORGET) {
                s.misses = 0;
            }
            s.misses += 1;
        }
        let backoff = (FIRST_WAIT * (1 << s.misses.saturating_sub(1).min(5))).min(MAX_BACKOFF);
        let wait = asked.clamp(backoff, MAX_PAUSE).max(left);
        s.until = Some(now + wait);
        wait
    }

    async fn turn(lane: &Arc<Self>) -> Turn {
        let turn = {
            let mut s = lane.state();
            if s.busy {
                let (tx, rx) = oneshot::channel();
                s.waiting.push_back(tx);
                Some(rx)
            } else {
                s.busy = true;
                None
            }
        };
        match turn {
            // The one before never leaves without passing the turn on.
            Some(rx) => rx.await.expect("a turn is passed on"),
            None => Turn(Some(lane.clone())),
        }
    }
}

/// The right to send now. Dropping it passes it on, also when the call was dropped.
struct Turn(Option<Arc<Lane>>);

impl Drop for Turn {
    fn drop(&mut self) {
        let Some(lane) = self.0.take() else { return };
        let mut s = lane.state();
        loop {
            let next = if lane.newest_first {
                s.waiting.pop_back()
            } else {
                s.waiting.pop_front()
            };
            let Some(next) = next else {
                s.busy = false;
                return;
            };
            match next.send(Turn(Some(lane.clone()))) {
                Ok(()) => return,
                // That caller is gone.
                Err(mut turn) => turn.0 = None,
            }
        }
    }
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests;
