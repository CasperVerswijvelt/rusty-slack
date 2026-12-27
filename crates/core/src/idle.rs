//! When the core thread has nothing left to do, for tests: what [`crate::Core::settle_for_test`]
//! waits for, and how a test holds or slows a core. Without `test-support` nothing here counts,
//! waits or holds.

use crate::Command;
use std::future::Future;
#[cfg(feature = "test-support")]
use std::{
    cell::RefCell,
    collections::VecDeque,
    sync::atomic::{AtomicUsize, Ordering},
    sync::{Arc, LazyLock, OnceLock, mpsc},
    time::Duration,
};
use tokio::sync::mpsc::UnboundedReceiver;

/// Work off the core thread that this core waits for: it is not idle while one lives. Made on
/// the core thread.
pub(crate) struct Busy {
    #[cfg(feature = "test-support")]
    open: Arc<AtomicUsize>,
}

impl Busy {
    pub fn new() -> Self {
        Busy {
            #[cfg(feature = "test-support")]
            open: LOCAL.with(|l| {
                l.open.fetch_add(1, Ordering::SeqCst);
                l.open.clone()
            }),
        }
    }
}

#[cfg(feature = "test-support")]
impl Drop for Busy {
    fn drop(&mut self) {
        self.open.fetch_sub(1, Ordering::SeqCst);
    }
}

/// Awaits `work` that runs on another thread (`spawn_blocking`, `tokio::fs`). What follows it up
/// to the next await, such as the publish, runs before the core can be idle.
pub(crate) async fn counted<T>(work: impl Future<Output = T>) -> T {
    let _busy = Busy::new();
    work.await
}

/// [`counted`] `spawn_blocking`.
pub(crate) fn counted_blocking<T: Send + 'static>(
    work: impl FnOnce() -> T + Send + 'static,
) -> impl Future<Output = Result<T, tokio::task::JoinError>> {
    counted(tokio::task::spawn_blocking(work))
}

/// `spawn_blocking` for work nobody awaits.
pub(crate) fn spawn_blocking_counted(work: impl FnOnce() + Send + 'static) {
    let job = tokio::task::spawn_blocking(work);
    #[cfg(feature = "test-support")]
    tokio::spawn(counted(job));
    #[cfg(not(feature = "test-support"))]
    drop(job);
}

/// The commands of a core with a session, in order.
pub(crate) struct Inbox {
    pub rx: UnboundedReceiver<Command>,
    /// Came while [`set_command_hold`] was on.
    #[cfg(feature = "test-support")]
    held: VecDeque<Command>,
}

impl Inbox {
    pub fn new(rx: UnboundedReceiver<Command>) -> Self {
        Inbox {
            rx,
            #[cfg(feature = "test-support")]
            held: VecDeque::new(),
        }
    }

    #[cfg(not(feature = "test-support"))]
    pub async fn next(&mut self) -> Option<Command> {
        self.rx.recv().await
    }

    /// The next command to handle. Tickets end here, also while the others are held.
    #[cfg(feature = "test-support")]
    pub async fn next(&mut self) -> Option<Command> {
        let mut hold = COMMAND_HOLD.subscribe();
        loop {
            let held = *hold.borrow_and_update();
            if !held && let Some(cmd) = self.held.pop_front() {
                slow();
                return Some(cmd);
            }
            tokio::select! {
                cmd = self.rx.recv() => match cmd {
                    Some(Command::Idle(ticket)) => {
                        LOCAL.with(|l| l.waiting.borrow_mut().push(ticket));
                    }
                    Some(cmd) => self.held.push_back(cmd),
                    // The core was dropped: what it was told before still counts.
                    None => return self.held.pop_front(),
                },
                _ = hold.changed() => {}
            }
        }
    }
}

/// Sleeps the test delay on this thread, if one is set. Hold no lock.
pub(crate) fn slow() {
    #[cfg(feature = "test-support")]
    if !core_delay().is_zero() {
        std::thread::sleep(core_delay());
    }
}

/// Sent by [`crate::Core::settle_for_test`]. Answered when it is dropped: by an idle core, one without a session, or one that ended.
#[cfg(feature = "test-support")]
#[doc(hidden)]
#[derive(Debug, Clone)]
pub struct IdleTicket(Arc<mpsc::Sender<()>>);

#[cfg(feature = "test-support")]
impl PartialEq for IdleTicket {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[cfg(feature = "test-support")]
impl Eq for IdleTicket {}

#[cfg(feature = "test-support")]
impl IdleTicket {
    pub(crate) fn new() -> (Self, mpsc::Receiver<()>) {
        let (tx, rx) = mpsc::channel();
        (IdleTicket(Arc::new(tx)), rx)
    }
}

/// Of one core thread.
#[cfg(feature = "test-support")]
#[derive(Default)]
struct Local {
    /// The [`Busy`] alive.
    open: Arc<AtomicUsize>,
    waiting: RefCell<Vec<IdleTicket>>,
}

#[cfg(feature = "test-support")]
thread_local!(static LOCAL: Local = Local::default());

/// The runtime's `on_thread_park`, which runs when no task is ready: with nothing busy either,
/// what is left waits for a timer or a socket.
#[cfg(feature = "test-support")]
pub(crate) fn parked() {
    LOCAL.with(|l| {
        if l.open.load(Ordering::SeqCst) == 0 {
            l.waiting.borrow_mut().clear();
        }
    });
}

#[cfg(feature = "test-support")]
static COMMAND_HOLD: LazyLock<tokio::sync::watch::Sender<bool>> = LazyLock::new(Default::default);

/// While on, no core with a session handles a command. They run in order once it is off.
#[cfg(feature = "test-support")]
pub fn set_command_hold(held: bool) {
    COMMAND_HOLD.send_replace(held);
}

#[cfg(feature = "test-support")]
static DELAY: OnceLock<Duration> = OnceLock::new();

/// How long a core sleeps before each command and each publish: `RUSTY_SLACK_TEST_SLOW_MS`, read
/// once, or [`set_core_delay`]. Zero by default.
#[cfg(feature = "test-support")]
pub fn core_delay() -> Duration {
    *DELAY.get_or_init(|| {
        let ms = std::env::var("RUSTY_SLACK_TEST_SLOW_MS").ok();
        Duration::from_millis(ms.map_or(0, |v| v.parse().expect("RUSTY_SLACK_TEST_SLOW_MS")))
    })
}

/// Sets the delay of this process. Call it before the first core starts.
#[cfg(feature = "test-support")]
pub fn set_core_delay(delay: Duration) {
    DELAY.set(delay).expect("the delay is already read");
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicBool;

    /// The ticket waits for work on the blocking pool, and for what follows its answer.
    #[test]
    fn work_on_the_blocking_pool_is_waited_for() {
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        let (ticket, idle) = IdleTicket::new();
        let published = Arc::new(AtomicBool::new(false));
        let done = published.clone();
        let core = std::thread::spawn(move || {
            let mut rt = tokio::runtime::Builder::new_current_thread();
            let rt = rt.on_thread_park(parked).build().unwrap();
            rt.block_on(async move {
                tokio::spawn(async move {
                    // Long enough for the thread to park before it.
                    let read = || std::thread::sleep(Duration::from_millis(200));
                    let _ = counted_blocking(read).await;
                    done.store(true, Ordering::SeqCst);
                });
                assert!(Inbox::new(rx).next().await.is_none());
            });
        });
        tx.send(Command::Idle(ticket)).unwrap();
        let answer = idle.recv_timeout(Duration::from_secs(20));
        assert_eq!(answer, Err(mpsc::RecvTimeoutError::Disconnected));
        assert!(published.load(Ordering::SeqCst));
        drop(tx);
        core.join().unwrap();
    }
}
