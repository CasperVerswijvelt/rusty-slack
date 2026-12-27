//! The fetch slots. A free one goes to the newest ask waiting: what a scroll just brought into
//! view, not what it passed. An older one gets its turn when nothing newer waits.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use tokio::sync::oneshot;

pub(super) struct FetchQueue(Mutex<Queue>);

struct Queue {
    free: usize,
    /// The waiting fetches by the order they were asked in; a cancelled one is skipped.
    waiting: BTreeMap<u64, oneshot::Sender<Turn>>,
}

/// One slot, handed on when dropped, so a fetch that fails, panics or is cancelled frees it too.
pub(super) struct Turn(Option<Arc<FetchQueue>>);

impl FetchQueue {
    pub(super) fn new(slots: usize) -> Arc<Self> {
        Arc::new(FetchQueue(Mutex::new(Queue {
            free: slots,
            waiting: BTreeMap::new(),
        })))
    }

    /// A slot for the ask numbered `ask` (a higher one is newer). The place in the queue is taken
    /// when this is first polled.
    pub(super) async fn turn(self: &Arc<Self>, ask: u64) -> Option<Turn> {
        let turn = {
            let mut q = self.0.lock().unwrap();
            if q.free > 0 {
                q.free -= 1;
                return Some(Turn(Some(self.clone())));
            }
            let (tx, rx) = oneshot::channel();
            q.waiting.insert(ask, tx);
            rx
        };
        turn.await.ok()
    }

    /// The asks waiting for a slot (tests).
    #[cfg(feature = "test-support")]
    pub(super) fn waiting(&self) -> usize {
        let q = self.0.lock().unwrap();
        q.waiting.values().filter(|w| !w.is_closed()).count()
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        let Some(queue) = self.0.take() else { return };
        let mut q = queue.0.lock().unwrap();
        while let Some((_, waiter)) = q.waiting.pop_last() {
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
        let mut f: Waiting = Box::pin(queue.turn(n));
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
