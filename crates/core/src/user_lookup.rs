//! The one place that asks `users.info`. Callers name the people they need; each is asked once
//! however many want it, paced under Slack's limit, the ones asked last first. Names are
//! published in batches as they come: nothing waits for all of them.
//!
//! People the cache knows are asked again once per run, after everyone else (#2): the cached
//! name shows meanwhile.

use crate::source::SlackSource;
use crate::sync::{Ctx, SyncError, user_record};
use slack_store::UserRecord;
use std::cmp::Reverse;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::Notify;
use tokio::task::JoinSet;
use tokio::time::{Instant, sleep_until, timeout_at};

/// Calls in flight at once.
const CALLS: usize = 4;
/// Slack takes about 100 a minute (tier 4): [`BURST`] at once, then 80 a minute.
const EVERY: Duration = Duration::from_millis(750);
const BURST: u32 = 20;
/// The part of the burst only [`Want::Now`] may use.
const KEPT_FOR_NOW: u32 = 10;
/// How long a load waits for names before it shows without them.
pub(crate) const NAMES_WAIT: Duration = Duration::from_secs(1);
/// Names that come this close together publish once.
const BATCH: Duration = Duration::from_millis(200);
/// How long an id Slack does not know is not asked again.
const NOBODY_FOR: Duration = Duration::from_secs(10 * 60);
/// The pause after a call that did not reach Slack.
const OFFLINE_WAIT: Duration = Duration::from_secs(30);

/// Who goes first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Want {
    /// Someone the user looks at.
    Now,
    /// Names in the sidebar.
    Soon,
    /// A cached user's refresh.
    Refresh,
}

/// Within a [`Want`] the last ask goes first, and an ask keeps its own order.
type Place = (Want, Reverse<u64>, usize);

#[derive(Default)]
pub(crate) struct UserLookup {
    state: Mutex<State>,
    /// The queue grew.
    wake: Notify,
    /// Some ids were answered.
    settled: Notify,
}

#[derive(Default)]
struct State {
    /// Answered or changed live this run: a refresh is of no use.
    fresh: HashSet<String>,
    /// Changed live this run: a reply may be older, so it is dropped.
    live: HashSet<String>,
    queue: BTreeMap<Place, String>,
    queued: HashMap<String, Place>,
    /// In flight, or answered and not yet applied.
    sent: HashMap<String, Place>,
    /// Slack does not know them, or may not show them, and since when.
    nobody: HashMap<String, Instant>,
    asks: u64,
    /// When the last call the pace allows for is used up.
    paid_until: Option<Instant>,
    paused_until: Option<Instant>,
    /// Signed out.
    closed: bool,
}

/// What the runner may do now.
#[derive(Debug, PartialEq, Eq)]
enum Next {
    Ask(String),
    At(Instant),
    Idle,
}

impl State {
    /// Whether `id` waits or is asked.
    fn open(&self, id: &str) -> bool {
        self.queued.contains_key(id) || self.sent.contains_key(id)
    }

    fn push(&mut self, id: String, place: Place) {
        match self.queued.get(&id) {
            Some(old) if *old <= place => return,
            Some(old) => {
                let old = *old;
                self.queue.remove(&old);
            }
            None => {}
        }
        self.queue.insert(place, id.clone());
        self.queued.insert(id, place);
    }

    fn next(&mut self, paced: bool) -> Next {
        let now = Instant::now();
        let Some((&place, _)) = self.queue.first_key_value() else {
            return Next::Idle;
        };
        if let Some(until) = self.paused_until.filter(|t| *t > now) {
            return Next::At(until);
        }
        if paced {
            let ahead = match place.0 {
                Want::Now => BURST - 1,
                Want::Soon | Want::Refresh => BURST - KEPT_FOR_NOW - 1,
            };
            let paid = self.paid_until.map_or(now, |t| t.max(now));
            let at = paid.checked_sub(EVERY * ahead).unwrap_or(now);
            if at > now {
                return Next::At(at);
            }
            self.paid_until = Some(paid + EVERY);
        }
        let (_, id) = self.queue.pop_first().expect("looked at above");
        self.queued.remove(&id);
        self.sent.insert(id.clone(), place);
        Next::Ask(id)
    }

    /// `id` was not answered: it keeps its place, and nobody is asked for `pause`.
    fn put_back(&mut self, id: String, pause: Duration) {
        if let Some(place) = self.sent.remove(&id) {
            self.push(id, place);
        }
        let until = Instant::now() + pause;
        self.paused_until = Some(self.paused_until.map_or(until, |t| t.max(until)));
    }
}

impl UserLookup {
    /// Asks for each of `ids`, in this order, known or not. One in flight is not asked twice:
    /// it only takes the better place, for when it is put back.
    pub fn ask(&self, ids: impl IntoIterator<Item = String>, want: Want) {
        let now = Instant::now();
        let mut s = self.state.lock().unwrap();
        if s.closed {
            return;
        }
        s.asks += 1;
        let ask = Reverse(s.asks);
        s.nobody.retain(|_, since| now - *since < NOBODY_FOR);
        for (n, id) in ids.into_iter().enumerate() {
            let place = (want, ask, n);
            if let Some(old) = s.sent.get_mut(&id) {
                *old = place.min(*old);
            } else if !s.nobody.contains_key(&id) {
                s.push(id, place);
            }
        }
        drop(s);
        self.wake.notify_one();
    }

    /// Queues each cached user in `ids` not yet fresh this run, after everyone else.
    pub fn refresh<'a>(&self, ids: impl IntoIterator<Item = &'a String>) {
        let stale: Vec<String> = {
            let s = self.state.lock().unwrap();
            let ids = ids.into_iter();
            ids.filter(|id| !s.fresh.contains(*id) && !s.open(id))
                .cloned()
                .collect()
        };
        if !stale.is_empty() {
            self.ask(stale, Want::Refresh);
        }
    }

    /// `ids` hold fresh data: no refresh this run.
    pub fn fresh<'a>(&self, ids: impl IntoIterator<Item = &'a String>) {
        let mut s = self.state.lock().unwrap();
        s.fresh.extend(ids.into_iter().cloned());
    }

    pub fn is_fresh(&self, id: &str) -> bool {
        self.state.lock().unwrap().fresh.contains(id)
    }

    /// `id` changed live: a reply for it is not applied.
    pub fn changed_live(&self, id: &str) {
        let mut s = self.state.lock().unwrap();
        s.fresh.insert(id.to_owned());
        s.live.insert(id.to_owned());
    }

    /// Slack told of `id`: it may be asked again.
    pub fn exists(&self, id: &str) {
        self.state.lock().unwrap().nobody.remove(id);
    }

    fn close(&self) {
        let mut s = self.state.lock().unwrap();
        *s = State {
            closed: true,
            ..State::default()
        };
        drop(s);
        self.settled.notify_waiters();
    }

    /// Waits until none of `ids` is open, or `until`.
    async fn wait(&self, ids: &[String], until: Option<Instant>) {
        loop {
            let settled = self.settled.notified();
            tokio::pin!(settled);
            // Before the look: an answer in between still wakes.
            settled.as_mut().enable();
            {
                let s = self.state.lock().unwrap();
                if !ids.iter().any(|id| s.open(id)) {
                    return;
                }
            }
            match until {
                Some(until) => {
                    if timeout_at(until, settled).await.is_err() {
                        return;
                    }
                }
                None => settled.await,
            }
        }
    }
}

impl<S: SlackSource + 'static> Ctx<S> {
    /// Loads `ids` from the cache and asks for the others. Returns once all are known, or
    /// after [`NAMES_WAIT`]: the rest fill in as they come.
    pub(crate) async fn know_users(
        &self,
        ids: impl IntoIterator<Item = String>,
    ) -> Result<(), SyncError> {
        let missing = self.known_users(ids.into_iter().collect())?;
        self.name_users(missing, Some(NAMES_WAIT)).await;
        Ok(())
    }

    /// Asks for `ids`, which the cache lacks, and waits for the answers, at most `wait`.
    pub(crate) async fn name_users(&self, ids: Vec<String>, wait: Option<Duration>) {
        if ids.is_empty() {
            return;
        }
        let until = wait.map(|w| Instant::now() + w);
        self.user_lookup.ask(ids.iter().cloned(), Want::Now);
        self.user_lookup.wait(&ids, until).await;
    }

    /// Asks for `ids`, for the sidebar. A snap waits for them ([`crate::Core::pending_loads`]).
    pub(crate) fn name_soon(self: &Arc<Self>, ids: Vec<String>) {
        self.user_lookup.ask(ids.iter().cloned(), Want::Soon);
        let ctx = self.clone();
        self.spawn_pending(async move { ctx.user_lookup.wait(&ids, None).await });
    }

    /// Applies answered users and publishes when that changed a name or picture.
    fn answered(&self, users: &mut Vec<UserRecord>, ids: &mut Vec<String>) {
        if ids.is_empty() {
            return;
        }
        let lookup = &self.user_lookup;
        let changed = {
            // No await from here to the write: a live change cannot slip in between.
            let live = |u: &UserRecord| lookup.state.lock().unwrap().live.contains(&u.id);
            users.retain(|u| !live(u));
            self.update_users(std::mem::take(users))
        };
        {
            let mut s = lookup.state.lock().unwrap();
            for id in ids.drain(..) {
                s.sent.remove(&id);
                s.fresh.insert(id);
            }
        }
        lookup.settled.notify_waiters();
        match changed {
            Ok(true) => self.publish(),
            Ok(false) => {}
            Err(e) => self.fail(e),
        }
    }
}

/// Asks for the queued users until sign-out.
pub(crate) async fn run<S: SlackSource + 'static>(ctx: Arc<Ctx<S>>) {
    let lookup = &ctx.user_lookup;
    // The demo's own answers cost nothing.
    let paced = !(ctx.source.demo_live() || ctx.source.demo_dialogs());
    let mut stop = ctx.stop.subscribe();
    let mut calls = JoinSet::new();
    let (mut users, mut ids) = (Vec::new(), Vec::new());
    let mut publish_at = None;
    while !*stop.borrow_and_update() {
        let mut next_at = None;
        while calls.len() < CALLS {
            let next = lookup.state.lock().unwrap().next(paced);
            match next {
                Next::Ask(id) => {
                    let src = ctx.source.clone();
                    calls.spawn(async move {
                        let answer = src.user_info(&id).await;
                        (id, answer)
                    });
                }
                Next::At(at) => {
                    next_at = Some(at);
                    break;
                }
                Next::Idle => break,
            }
        }
        if calls.is_empty() || publish_at.is_some_and(|at| at <= Instant::now()) {
            ctx.answered(&mut users, &mut ids);
            publish_at = None;
        }
        let timer = [next_at, publish_at].into_iter().flatten().min();
        tokio::select! {
            _ = stop.changed() => {}
            () = lookup.wake.notified() => {}
            () = async { sleep_until(timer.expect("checked")).await }, if timer.is_some() => {}
            Some(done) = calls.join_next() => {
                let (id, answer) = done.expect("users.info task panicked");
                match answer {
                    Ok(u) => users.push(user_record(u)),
                    Err(e @ slack_api::Error::InvalidAuth) => {
                        ctx.fail(e.into());
                        break;
                    }
                    Err(slack_api::Error::RateLimited { retry_after }) => {
                        let wait = retry_after.max(Duration::from_secs(1));
                        lookup.state.lock().unwrap().put_back(id, wait);
                        continue;
                    }
                    Err(e) if offline(&e) => {
                        lookup.state.lock().unwrap().put_back(id, OFFLINE_WAIT);
                        continue;
                    }
                    Err(slack_api::Error::Slack { code })
                        if code == "user_not_found" || code == "user_not_visible" =>
                    {
                        let now = Instant::now();
                        lookup.state.lock().unwrap().nobody.insert(id.clone(), now);
                    }
                    // The next load that needs them asks again.
                    Err(_) => {}
                }
                ids.push(id);
                publish_at.get_or_insert(Instant::now() + BATCH);
            }
        }
    }
    lookup.close();
}

/// The call did not reach Slack.
fn offline(e: &slack_api::Error) -> bool {
    match e {
        slack_api::Error::Proxy(_) => true,
        slack_api::Error::Http(_) => {
            !e.may_have_run() && !matches!(e, slack_api::Error::Http(h) if h.status().is_some())
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests;
