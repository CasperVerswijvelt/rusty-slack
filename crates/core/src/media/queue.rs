//! The fetch slots. A free one goes to the waiting key asked for or drawn last: what is on screen,
//! not what a scroll passed. An older one gets its turn when nothing newer waits.

use super::MediaKey;
use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex};
use tokio::sync::oneshot;

pub(super) struct FetchQueue(Mutex<Queue>);

struct Queue {
    free: usize,
    /// The waiting fetches by place, the highest goes first; a cancelled one is skipped.
    waiting: BTreeMap<u64, (MediaKey, oneshot::Sender<Turn>)>,
    /// The place each waiting key has in `waiting`.
    places: HashMap<MediaKey, u64>,
}

/// One slot, handed on when dropped, so a fetch that fails, panics or is cancelled frees it too.
pub(super) struct Turn(Option<Arc<FetchQueue>>);

impl FetchQueue {
    pub(super) fn new(slots: usize) -> Arc<Self> {
        Arc::new(FetchQueue(Mutex::new(Queue {
            free: slots,
            waiting: BTreeMap::new(),
            places: HashMap::new(),
        })))
    }

    /// A slot for `key`, at place `ask` (a higher one is newer). The place in the queue is taken
    /// when this is first polled.
    pub(super) async fn turn(self: &Arc<Self>, key: &MediaKey, ask: u64) -> Option<Turn> {
        let turn = {
            let mut q = self.0.lock().unwrap();
            if q.free > 0 {
                q.free -= 1;
                return Some(Turn(Some(self.clone())));
            }
            let (tx, rx) = oneshot::channel();
            q.waiting.insert(ask, (key.clone(), tx));
            q.places.insert(key.clone(), ask);
            rx
        };
        turn.await.ok()
    }

    /// Moves `key` to place `ask`; nothing when it does not wait for a slot.
    pub(super) fn renew(&self, key: &MediaKey, ask: u64) {
        let mut q = self.0.lock().unwrap();
        let Some(place) = q.places.get_mut(key) else {
            return;
        };
        let old = std::mem::replace(place, ask);
        if let Some(waiting) = q.waiting.remove(&old) {
            q.waiting.insert(ask, waiting);
        }
    }

    /// The keys waiting for a slot, the next one first (tests).
    #[cfg(feature = "test-support")]
    pub(super) fn queued(&self) -> Vec<MediaKey> {
        let q = self.0.lock().unwrap();
        let open = q.waiting.values().rev().filter(|(_, w)| !w.is_closed());
        open.map(|(key, _)| key.clone()).collect()
    }

    /// Takes every free slot; none is handed on until they are dropped (tests).
    #[cfg(feature = "test-support")]
    pub(super) fn hold(self: &Arc<Self>) -> Vec<Turn> {
        let free = std::mem::take(&mut self.0.lock().unwrap().free);
        (0..free).map(|_| Turn(Some(self.clone()))).collect()
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        let Some(queue) = self.0.take() else { return };
        let mut q = queue.0.lock().unwrap();
        while let Some((place, (key, waiter))) = q.waiting.pop_last() {
            if q.places.get(&key) == Some(&place) {
                q.places.remove(&key);
            }
            match waiter.send(Turn(Some(queue.clone()))) {
                Ok(()) => return,
                // Cancelled. Disarmed: dropping it here would lock again.
                Err(mut unused) => unused.0 = None,
            }
        }
        q.free += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::future::Future;
    use std::pin::Pin;
    use std::task::{Context, Poll, Waker};

    type Waiting<'a> = Pin<Box<dyn Future<Output = Option<Turn>> + 'a>>;

    fn poll(f: &mut Waiting) -> Option<Turn> {
        match f.as_mut().poll(&mut Context::from_waker(Waker::noop())) {
            Poll::Ready(turn) => Some(turn.expect("the queue lives")),
            Poll::Pending => None,
        }
    }

    /// A new ask, in its place in the queue (or with its slot, when one was free).
    fn ask(queue: &Arc<FetchQueue>, n: u64) -> (Waiting<'_>, Option<Turn>) {
        ask_for(queue, &n.to_string(), n)
    }

    /// As [`ask`], for the key named `name`.
    fn ask_for<'a>(queue: &'a Arc<FetchQueue>, name: &str, n: u64) -> (Waiting<'a>, Option<Turn>) {
        let key = MediaKey(name.into());
        let mut f: Waiting = Box::pin(async move { queue.turn(&key, n).await });
        let turn = poll(&mut f);
        (f, turn)
    }

    #[test]
    fn the_newest_waiting_ask_goes_next() {
        let queue = FetchQueue::new(1);
        let (_, first) = ask(&queue, 0);
        assert!(first.is_some());
        // Ask 2 reaches the queue last: the order of asking counts.
        let (mut a, _) = ask(&queue, 1);
        let (mut c, _) = ask(&queue, 3);
        let (mut b, _) = ask(&queue, 2);
        drop(first);
        assert!(poll(&mut a).is_none() && poll(&mut b).is_none());
        let third = poll(&mut c).expect("newest");
        drop(third);
        assert!(poll(&mut a).is_none());
        let second = poll(&mut b).expect("next newest");
        drop(second);
        assert!(poll(&mut a).is_some(), "the oldest still runs");
    }

    /// A key drawn again goes next, however long ago it was asked for.
    #[test]
    fn a_renewed_key_goes_next() {
        let key = |name: &str| MediaKey(name.into());
        let queue = FetchQueue::new(1);
        let (_, first) = ask_for(&queue, "held", 0);
        let (mut a, _) = ask_for(&queue, "a", 1);
        let (mut b, _) = ask_for(&queue, "b", 2);
        let (mut c, _) = ask_for(&queue, "c", 3);
        queue.renew(&key("a"), 4);
        // Neither one that has its slot nor one that never asked takes a place.
        queue.renew(&key("held"), 5);
        queue.renew(&key("gone"), 6);
        drop(first);
        assert!(poll(&mut b).is_none() && poll(&mut c).is_none());
        let turn = poll(&mut a).expect("renewed");
        drop(turn);
        assert!(poll(&mut b).is_none());
        drop(poll(&mut c).expect("then the newest"));
        drop(poll(&mut b).expect("then the oldest"));
        queue.renew(&key("a"), 7);
        assert!(queue.0.lock().unwrap().places.is_empty());
        let (_, free) = ask_for(&queue, "d", 8);
        assert!(free.is_some(), "the slot came back");
    }

    #[test]
    fn a_cancelled_waiter_holds_no_slot() {
        let queue = FetchQueue::new(1);
        let (_, first) = ask(&queue, 0);
        let (mut old, _) = ask(&queue, 1);
        // Gone before its turn.
        drop(ask(&queue, 2).0);
        drop(first);
        let turn = poll(&mut old).expect("skips the cancelled one");
        // Gone after it was handed the slot and before it took it.
        let (handed, _) = ask(&queue, 3);
        drop(turn);
        drop(handed);
        assert!(ask(&queue, 4).1.is_some(), "the slot came back");
    }

    #[test]
    fn a_panic_frees_the_slot() {
        let queue = FetchQueue::new(1);
        let (_, turn) = ask(&queue, 0);
        let unwound = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
            let _turn = turn;
            panic!("a fetch");
        }));
        assert!(unwound.is_err());
        assert!(ask(&queue, 1).1.is_some());
    }
}
