//! The cache file when it is damaged, full or cannot be written: the user is told once, and what
//! it did not take stays in memory and is tried again every [`RETRY`].

use super::full::sync;
use super::{Ctx, MEMORY_CACHE, Status};
use crate::source::SlackSource;
use crate::{drafts, outbox, unsent};
use slack_store::Trouble;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::Notify;

/// How long what was not written waits for the next try.
const RETRY: Duration = Duration::from_secs(30);

/// Said at the start that rebuilt a damaged cache.
const REBUILT: &str =
    "The local cache was damaged. Drafts and choices that could be read are back.";

/// How the cache file opened.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Opened {
    File,
    /// It was damaged: a new one holds what could be read.
    Rebuilt,
    /// It could not be opened: the cache is in memory.
    Memory,
}

#[derive(Default)]
pub(crate) struct Disk {
    /// The cache is in memory and the status did not say so yet.
    pub(super) in_memory: AtomicBool,
    rebuilt: AtomicBool,
    /// The last trouble met, for [`watch`].
    met: Mutex<Option<Trouble>>,
    wake: Notify,
}

impl Disk {
    pub(super) fn opened(&self, how: Opened) {
        self.in_memory
            .store(how == Opened::Memory, Ordering::SeqCst);
        self.rebuilt.store(how == Opened::Rebuilt, Ordering::SeqCst);
    }

    /// The file did not take a write, or could not be read. A leaf lock.
    pub(crate) fn met(&self, trouble: Trouble) {
        *self.met.lock().unwrap() = Some(trouble);
        self.wake.notify_one();
    }

    /// [`Disk::met`] when that is why `e` failed.
    pub(crate) fn failed(&self, e: &slack_store::Error) {
        if let Some(trouble) = e.trouble() {
            self.met(trouble);
        }
    }
}

/// What the status line says of `trouble`.
pub(super) fn words(trouble: Trouble) -> &'static str {
    match trouble {
        Trouble::Full => {
            "Your disk is full. What you type stays in memory until there is room: don't quit yet."
        }
        Trouble::Damaged => "The local cache is damaged. It is repaired at the next start.",
        Trouble::Unwritable => {
            "Can't write to the local cache. What you type stays in memory for now."
        }
    }
}

/// Says how the cache opened, then keeps trying what the file did not take.
pub(super) async fn watch<S: SlackSource + 'static>(ctx: Arc<Ctx<S>>) {
    if ctx.disk.in_memory.load(Ordering::SeqCst) {
        ctx.toast(MEMORY_CACHE, None);
    } else if ctx.disk.rebuilt.load(Ordering::SeqCst) {
        ctx.toast(REBUILT, None);
    }
    loop {
        ctx.disk.wake.notified().await;
        let Some(trouble) = ctx.disk.met.lock().unwrap().take() else {
            continue;
        };
        if trouble == Trouble::Damaged {
            ctx.store.lock().unwrap().ask_repair();
        }
        if !waits(&ctx) {
            continue;
        }
        let said = words(trouble);
        set_status(&ctx, |s| {
            (!s.session_ended()).then(|| Status::Error(said.into()))
        });
        while waits(&ctx) {
            tokio::time::sleep(RETRY).await;
            if ctx.signed_out() {
                return;
            }
            write_again(&ctx);
        }
        // What the tries met themselves.
        ctx.disk.met.lock().unwrap().take();
        if !ctx.sync_ok.load(Ordering::SeqCst) {
            tokio::spawn(sync(ctx.clone(), false));
        }
        let ok = ctx.sync_ok.load(Ordering::SeqCst);
        let ours = |s: &Status| matches!(s, Status::Error(t) if t == said);
        set_status(&ctx, |s| (ok && ours(s)).then_some(Status::Ready));
    }
}

fn set_status<S>(ctx: &Ctx<S>, next: impl FnOnce(&Status) -> Option<Status>) {
    {
        let mut m = ctx.model.lock().unwrap();
        let Some(next) = next(&m.status).filter(|n| *n != m.status) else {
            return;
        };
        m.status = next;
    }
    ctx.publish();
}

/// Whether anything is in memory only that belongs in the file.
fn waits<S>(ctx: &Ctx<S>) -> bool {
    drafts::failed(ctx) || outbox::unkept(ctx) || ctx.store.lock().unwrap().waiting().is_some()
}

/// Writes all that waits; what fails waits on.
pub(super) fn write_again<S: SlackSource>(ctx: &Ctx<S>) {
    if ctx.signed_out() {
        return;
    }
    let _ = ctx.store.lock().unwrap().write_waiting();
    outbox::keep_again(ctx);
    unsent::write_waiting(ctx);
    drafts::write_failed(ctx);
}

#[cfg(test)]
mod tests;
