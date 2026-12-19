//! Cached users are refetched once per run, in the background, the first time they are
//! needed (#2). The cached name shows meanwhile. The queue yields to foreground calls: one
//! `users.info` at a time, and none more this run once Slack rate-limits it.

use crate::source::SlackSource;
use crate::sync::{Ctx, user_record};
use std::collections::HashSet;
use std::sync::{Arc, Mutex};
use tokio::sync::Notify;

/// The users fresh this run and those waiting for a refetch.
#[derive(Default)]
pub(crate) struct UserRefresh {
    state: Mutex<State>,
    wake: Notify,
}

#[derive(Default)]
struct State {
    /// Fetched, changed live, or queued this run: never queued again.
    fresh: HashSet<String>,
    /// Changed live this run: a refetch reply may be older, so it is dropped.
    live: HashSet<String>,
    queue: Vec<String>,
    /// Rate-limited: no more refetches this run.
    stopped: bool,
}

impl UserRefresh {
    /// Queues each cached user in `ids` not yet fresh this run.
    pub fn need<'a>(&self, ids: impl IntoIterator<Item = &'a String>) {
        let mut s = self.state.lock().unwrap();
        if s.stopped {
            return;
        }
        let before = s.queue.len();
        for id in ids {
            if s.fresh.insert(id.clone()) {
                s.queue.push(id.clone());
            }
        }
        if s.queue.len() > before {
            self.wake.notify_one();
        }
    }

    /// `ids` hold fresh data: no refetch this run.
    pub fn fresh<'a>(&self, ids: impl IntoIterator<Item = &'a String>) {
        let mut s = self.state.lock().unwrap();
        s.fresh.extend(ids.into_iter().cloned());
    }

    /// Marks `id` fresh: true when it was not yet, so the caller fetches it once this run.
    pub fn claim(&self, id: &str) -> bool {
        self.state.lock().unwrap().fresh.insert(id.to_owned())
    }

    /// `id` changed live: a refetch reply for it is not applied.
    pub fn changed_live(&self, id: &str) {
        let mut s = self.state.lock().unwrap();
        s.fresh.insert(id.to_owned());
        s.live.insert(id.to_owned());
    }

    fn next(&self) -> Option<String> {
        let mut s = self.state.lock().unwrap();
        (!s.queue.is_empty()).then(|| s.queue.remove(0))
    }

    pub(crate) fn is_live(&self, id: &str) -> bool {
        self.state.lock().unwrap().live.contains(id)
    }

    fn stop(&self) {
        let mut s = self.state.lock().unwrap();
        s.stopped = true;
        s.queue.clear();
    }
}

/// The one background queue: refetches queued users one at a time and publishes when a
/// name or avatar changed. A failed fetch keeps the cached user; a rate limit ends the
/// queue for the run.
pub(crate) async fn run<S: SlackSource + 'static>(ctx: Arc<Ctx<S>>) {
    loop {
        ctx.user_refresh.wake.notified().await;
        while let Some(id) = ctx.user_refresh.next() {
            if *ctx.stop.borrow() {
                return;
            }
            // Invalid auth surfaces through the next foreground call.
            let user = match ctx.source.user_info(&id).await {
                Ok(u) => user_record(u),
                Err(slack_api::Error::RateLimited { .. }) => {
                    ctx.user_refresh.stop();
                    break;
                }
                Err(_) => continue,
            };
            // No await from here to the write: a live change cannot slip in between.
            if ctx.user_refresh.is_live(&id) {
                continue;
            }
            match ctx.update_users(vec![user]) {
                Ok(true) => ctx.publish(),
                Ok(false) => {}
                Err(e) => ctx.fail(e),
            }
        }
    }
}
