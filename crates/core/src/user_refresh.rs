//! Cached users are refetched once per run, in the background, the first time they are
//! needed (#2). The cached name shows meanwhile.

use crate::source::SlackSource;
use crate::sync::{Ctx, fetch_users};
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
    queue: Vec<String>,
}

impl UserRefresh {
    /// Queues each cached user in `ids` not yet fresh this run.
    pub fn need<'a>(&self, ids: impl IntoIterator<Item = &'a String>) {
        let mut s = self.state.lock().unwrap();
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

    fn take(&self) -> Vec<String> {
        std::mem::take(&mut self.state.lock().unwrap().queue)
    }
}

/// The one background queue: refetches queued users, at most `USER_FETCHES` at once, and
/// publishes when a name or avatar changed. A failed fetch keeps the cached user.
pub(crate) async fn run<S: SlackSource + 'static>(ctx: Arc<Ctx<S>>) {
    loop {
        ctx.user_refresh.wake.notified().await;
        loop {
            let ids = ctx.user_refresh.take();
            if ids.is_empty() {
                break;
            }
            if *ctx.stop.borrow() {
                return;
            }
            // Invalid auth surfaces through the next foreground call.
            let Ok(users) = fetch_users(&ctx.source, ids).await else {
                continue;
            };
            match ctx.update_users(users) {
                Ok(true) => ctx.publish(),
                Ok(false) => {}
                Err(e) => ctx.fail(e),
            }
        }
    }
}
