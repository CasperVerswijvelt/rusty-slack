//! The cache file when it is damaged, full or cannot be written: the user is told once, and what
//! it did not take stays in memory and is tried again every [`RETRY`]. A damaged one is rebuilt at
//! once, and what it lost is written again from memory.

use super::full::sync_fresh;
use super::{Ctx, MEMORY_CACHE, Status};
use crate::source::SlackSource;
use crate::{drafts, outbox, saved_drafts, unsent};
use slack_store::{Store, Trouble};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::Notify;

/// How long what was not written waits for the next try.
const RETRY: Duration = Duration::from_secs(30);

/// Said at the start that rebuilt a damaged cache.
const REBUILT: &str =
    "The local cache was damaged. Drafts and choices that could be read are back.";

/// Said at the start that could not read all that only the cache has.
const UNREAD: &str = "Couldn't read some drafts or choices from the local cache.";

/// How the cache file opened.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Opened {
    File,
    /// It was damaged: a new one holds what could be read.
    Rebuilt,
    /// Something only it has could not be read.
    Unread,
    /// It could not be opened: the cache is in memory.
    Memory,
}

#[derive(Default)]
pub(crate) struct Disk {
    /// The cache is in memory and the status did not say so yet.
    pub(super) in_memory: AtomicBool,
    unread: AtomicBool,
    /// It was rebuilt and the user was not told yet.
    rebuilt: AtomicBool,
    /// Damage was met and not repaired yet.
    damaged: AtomicBool,
    /// Held for a whole [`repair`]. Taken before any other lock.
    repairing: Mutex<()>,
    /// The last trouble met, for [`watch`].
    met: Mutex<Option<Trouble>>,
    wake: Notify,
}

impl Disk {
    pub(super) fn opened(&self, how: Opened) {
        self.in_memory
            .store(how == Opened::Memory, Ordering::SeqCst);
        self.unread.store(how == Opened::Unread, Ordering::SeqCst);
        self.rebuilt.store(how == Opened::Rebuilt, Ordering::SeqCst);
    }

    /// The file did not take a write, or could not be read. A leaf lock.
    pub(crate) fn met(&self, trouble: Trouble) {
        if trouble == Trouble::Damaged {
            self.damaged.store(true, Ordering::SeqCst);
        }
        *self.met.lock().unwrap() = Some(trouble);
        self.wake.notify_one();
    }

    /// Damage was met and no repair has ended it.
    pub(super) fn is_damaged(&self) -> bool {
        self.damaged.load(Ordering::SeqCst)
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
        Trouble::Damaged => {
            "The local cache is damaged and is being repaired. What you type stays in memory \
             until then: don't quit yet."
        }
        Trouble::Unwritable => {
            "Can't write to the local cache. What you type stays in memory for now."
        }
    }
}

/// Says how the cache opened, then keeps trying what the file did not take.
pub(super) async fn watch<S: SlackSource + 'static>(ctx: Arc<Ctx<S>>) {
    if ctx.disk.in_memory.load(Ordering::SeqCst) {
        ctx.toast(MEMORY_CACHE, None);
    } else if ctx.disk.rebuilt.swap(false, Ordering::SeqCst) {
        ctx.toast(REBUILT, None);
    } else if ctx.disk.unread.load(Ordering::SeqCst) {
        ctx.toast(UNREAD, None);
    }
    loop {
        ctx.disk.wake.notified().await;
        let Some(trouble) = ctx.disk.met.lock().unwrap().take() else {
            continue;
        };
        repair(&ctx);
        let waited = waits(&ctx);
        ctx.shared.troubled.store(waited, Ordering::SeqCst);
        // The connection's trouble that the words on the disk replace.
        let mut before = None;
        if waited {
            set_status(&ctx, |s| {
                if s.session_ended() {
                    return None;
                }
                let other = matches!(s, Status::Offline | Status::Error(_)) && !ours(s);
                before = other.then(|| s.clone());
                Some(Status::Error(words(trouble).into()))
            });
        }
        while waits(&ctx) {
            tokio::time::sleep(RETRY).await;
            if ctx.signed_out() {
                return;
            }
            write_again(&ctx);
            // What the tries met themselves.
            ctx.disk.met.lock().unwrap().take();
            repair(&ctx);
        }
        ctx.shared.troubled.store(false, Ordering::SeqCst);
        let rebuilt = ctx.disk.rebuilt.swap(false, Ordering::SeqCst);
        if !waited && !rebuilt {
            continue;
        }
        if rebuilt {
            ctx.toast(REBUILT, None);
        }
        let ok = ctx.sync_ok.load(Ordering::SeqCst);
        // The new file has nothing of Slack's yet, or only the end of a running sync. What it
        // was `before` may be over: the sync tells.
        if rebuilt || !ok || before.is_some() {
            tokio::spawn(sync_fresh(ctx.clone()));
        }
        let now = before.or(ok.then_some(Status::Ready));
        set_status(&ctx, |s| now.filter(|_| ours(s)));
    }
}

/// Whether `s` is of [`words`].
fn ours(s: &Status) -> bool {
    let all = [Trouble::Full, Trouble::Damaged, Trouble::Unwritable].map(words);
    matches!(s, Status::Error(t) if all.contains(&t.as_str()))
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

/// Whether the file is damaged, or anything is in memory only that belongs in it.
fn waits<S>(ctx: &Ctx<S>) -> bool {
    ctx.disk.damaged.load(Ordering::SeqCst)
        || drafts::failed(ctx)
        || outbox::unkept(ctx)
        || ctx.store.lock().unwrap().waiting().is_some()
        || ctx.model.lock().unwrap().saved.lost
}

/// Rebuilds the file when damage was met, and writes to the new one what waits and what of the
/// drafts, saved drafts and unsent messages in memory it lost. When that fails, [`watch`] and [`flush`] try
/// again. Returns once no repair runs.
fn repair<S: SlackSource>(ctx: &Ctx<S>) {
    let _one = ctx.disk.repairing.lock().unwrap();
    if !ctx.disk.damaged.load(Ordering::SeqCst) {
        return;
    }
    let lost = {
        // A quit writes no draft to a file being rebuilt.
        let _disk = ctx.unsaved().lock_disk();
        if ctx.signed_out() {
            return;
        }
        let Ok(rebuilt) = ctx.store.lock().unwrap().repair() else {
            ctx.unsaved().doubt_stored();
            return;
        };
        ctx.disk.damaged.store(false, Ordering::SeqCst);
        if !rebuilt {
            return;
        }
        ctx.disk.rebuilt.store(true, Ordering::SeqCst);
        ctx.unsaved().lost(&ctx.store.lock().unwrap())
    };
    drafts::rewrite(ctx, lost);
    {
        let mut m = ctx.model.lock().unwrap();
        let store = ctx.store.lock().unwrap();
        outbox::rewrite(&mut m, &store);
        unsent::rewrite(&m, ctx.unsaved(), &store);
        m.saved.lost = !m.saved.list.is_empty();
    }
    write_again(ctx);
}

/// Writes everything now (quit).
pub(super) fn flush<S: SlackSource>(ctx: &Ctx<S>) {
    write_again(ctx);
    drafts::flush(ctx);
    repair(ctx);
    if waits(ctx) {
        write_again(ctx);
    }
}

/// `read` of a kept table after the start: what damage hid is read again from the rebuilt file.
pub(crate) fn load<S: SlackSource, T: Default>(
    ctx: &Ctx<S>,
    read: impl Fn(&Store) -> slack_store::Result<T>,
) -> T {
    let once = || read(&ctx.store.lock().unwrap()).inspect_err(|e| ctx.disk.failed(e));
    let again = |_| {
        repair(ctx);
        once()
    };
    once().or_else(again).unwrap_or_else(|_| {
        eprintln!("slack-core: a list only the local cache has could not be read");
        T::default()
    })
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
    let _ = saved_drafts::write_lost(ctx);
}

#[cfg(test)]
mod tests;
#[cfg(test)]
pub(super) use tests::{damage, started_in_file};
