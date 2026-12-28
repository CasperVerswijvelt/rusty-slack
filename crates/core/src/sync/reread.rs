//! Rereads of the lists another client can change: the stars, the saved messages (#77) and the
//! custom emoji. Live events of unconfirmed shape and reconnects only trigger one. One limiter
//! for all.

use super::serve::Ctx;
use super::{emoji, later, sections};
use crate::pins::PinItem;
use crate::source::SlackSource;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::{Notify, oneshot};
use tokio::time::Instant;

/// Triggers this close together share one read.
const JOIN: Duration = Duration::from_secs(2);
/// The least time between two rereads of one list.
const EVERY: Duration = Duration::from_secs(60);

#[derive(Debug, Clone, Copy)]
pub(crate) enum List {
    Stars,
    Saved,
    Emoji,
}

/// How a read of a list ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Outcome {
    Applied,
    /// The list we have stays; the next trigger tries again.
    Failed,
    /// It overlapped a write of ours, a live change or a newer read: dropped, and still owed.
    Crossed,
}

#[derive(Default)]
pub(crate) struct Rereads {
    pub stars: Arc<Reread>,
    pub saved: Arc<Reread>,
    pub emoji: Arc<Reread>,
    /// The section list: read by the syncs, again when one crossed a write.
    pub sections: Arc<Reread>,
    /// What the lost answers waiting for a list share.
    pub(super) saved_read: SharedRead<(), later::Items>,
    pub(super) activity_read: SharedRead<(), Vec<slack_api::ActivityItem>>,
    /// By channel.
    pub(super) pins_read: SharedRead<String, Vec<PinItem>>,
    /// The first connect came: launch reads the lists itself.
    connected: AtomicBool,
}

impl Rereads {
    /// Whether the gateway connected before.
    pub(crate) fn connected(&self) -> bool {
        self.connected.load(Ordering::SeqCst)
    }

    fn of(&self, list: List) -> &Arc<Reread> {
        match list {
            List::Stars => &self.stars,
            List::Saved => &self.saved,
            List::Emoji => &self.emoji,
        }
    }
}

/// One read of list `K` answers everyone who waits for it when it starts. Nobody joins a read
/// under way: it may be from before their write.
pub(super) struct SharedRead<K, T> {
    waiting: Mutex<Vec<Waiter<K, T>>>,
    reading: tokio::sync::Mutex<()>,
}

type Waiter<K, T> = (K, oneshot::Sender<Option<Arc<T>>>);

impl<K, T> Default for SharedRead<K, T> {
    fn default() -> Self {
        Self {
            waiting: Mutex::default(),
            reading: Default::default(),
        }
    }
}

impl<K: Clone + PartialEq, T> SharedRead<K, T> {
    /// The list as `fetch` reads it, or as another one waiting did.
    pub async fn read(&self, key: K, fetch: impl Future<Output = Option<T>>) -> Option<Arc<T>> {
        let (tx, mut answer) = oneshot::channel();
        self.waiting.lock().unwrap().push((key.clone(), tx));
        let _reading = self.reading.lock().await;
        if let Ok(answer) = answer.try_recv() {
            return answer;
        }
        let sharing: Vec<_> = {
            let mut waiting = self.waiting.lock().unwrap();
            waiting.extract_if(.., |(k, _)| *k == key).collect()
        };
        let list = fetch.await.map(Arc::new);
        for (_, tx) in sharing {
            let _ = tx.send(list.clone());
        }
        list
    }
}

/// The rereads of one list, and our writes to it.
#[derive(Default)]
pub(crate) struct Reread {
    state: Mutex<State>,
    /// The last write in flight ended.
    settled: Notify,
}

#[derive(Default)]
struct State {
    running: bool,
    /// A trigger came since the last read began.
    again: bool,
    last: Option<Instant>,
    /// Our writes in flight.
    writes: usize,
    /// Moves at every start and end of a write, every change of the list and every applied read.
    changes: u64,
}

impl Reread {
    /// A write of ours starts; it lasts until the guard drops, after any rollback.
    pub fn write(self: &Arc<Self>) -> Write {
        let mut s = self.state.lock().unwrap();
        s.writes += 1;
        s.changes += 1;
        Write(self.clone())
    }

    /// The list changed: a read in flight is stale. Called under the model lock, as
    /// [`Reread::claim`] is, so none is applied over the change.
    pub fn changed(&self) {
        self.state.lock().unwrap().changes += 1;
    }

    /// Where a read starts, for [`Reread::claim`]; `None` while a write runs.
    pub fn start(&self) -> Option<u64> {
        let s = self.state.lock().unwrap();
        (s.writes == 0).then_some(s.changes)
    }

    /// Whether no write of ours touched the list since a read began at `started`.
    pub fn unchanged(&self, started: Option<u64>) -> bool {
        started == Some(self.state.lock().unwrap().changes)
    }

    /// Whether the read begun at `started` may be applied: nothing changed since.
    pub fn claim(&self, started: Option<u64>) -> bool {
        let mut s = self.state.lock().unwrap();
        let ok = started == Some(s.changes);
        s.changes += u64::from(ok);
        ok
    }

    /// Waits until no write is in flight. A load and a reread can wait at once.
    pub async fn writes_settled(&self) {
        loop {
            // Made before the check, so a write that ends in between still wakes it.
            let settled = self.settled.notified();
            if self.state.lock().unwrap().writes == 0 {
                return;
            }
            settled.await;
        }
    }
}

/// A write in flight ([`Reread::write`]).
pub(crate) struct Write(Arc<Reread>);

impl Drop for Write {
    fn drop(&mut self) {
        let mut s = self.0.state.lock().unwrap();
        s.writes -= 1;
        s.changes += 1;
        if s.writes == 0 {
            self.0.settled.notify_waiters();
        }
    }
}

/// The gateway connected. After the first time a gap may hide changes: the lists again, and an
/// open "Files and links" tab. `full`: a full sync follows, which reads the stars.
pub(crate) fn on_connect<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, full: bool) {
    if ctx.rereads.connected.swap(true, Ordering::SeqCst) {
        if !full {
            trigger(ctx, List::Stars);
        }
        trigger(ctx, List::Saved);
        trigger(ctx, List::Emoji);
        let open = ctx.model.lock().unwrap().open.selected.clone();
        if let Some(c) = open {
            super::channel_files::changed(ctx, &c);
        }
    }
}

/// `list` may have changed elsewhere: read it again after [`JOIN`], at most once per
/// [`EVERY`]. A trigger during a read asks for one more. Sign-out cancels it.
pub(crate) fn trigger<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, list: List) {
    {
        let mut s = ctx.rereads.of(list).state.lock().unwrap();
        s.again = true;
        if std::mem::replace(&mut s.running, true) {
            return;
        }
    }
    let ctx = ctx.clone();
    tokio::spawn(async move {
        let mut stop = ctx.stop.subscribe();
        tokio::select! {
            biased;
            _ = stop.wait_for(|s| *s) => {}
            _ = run(&ctx, list) => {}
        }
    });
}

async fn run<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, list: List) {
    let reread = ctx.rereads.of(list);
    loop {
        let at = {
            let last = reread.state.lock().unwrap().last;
            let join = Instant::now() + JOIN;
            last.map_or(join, |l| (l + EVERY).max(join))
        };
        tokio::time::sleep_until(at).await;
        reread.writes_settled().await;
        {
            let mut s = reread.state.lock().unwrap();
            // Triggers until now are in this read.
            s.again = false;
            s.last = Some(Instant::now());
        }
        let outcome = match list {
            List::Stars => sections::read_starred(ctx).await,
            List::Saved => later::reread(ctx).await,
            List::Emoji => emoji::read(ctx).await,
        };
        let mut s = reread.state.lock().unwrap();
        s.again |= outcome == Outcome::Crossed;
        if !s.again {
            s.running = false;
            return;
        }
    }
}
