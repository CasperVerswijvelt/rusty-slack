//! A quit while text the user typed cannot be written, because the disk refuses it: the UI asks
//! before it goes. A slow core thread and other data (choices) never hold a quit. The read marks
//! due are sent on the way out: Slack gets half of [`FLUSH_WAIT`] to answer, then they are lost.

use super::{Core, Ctx, FLUSH_WAIT, Shared, read_marks, windows};
use crate::outbox;
use crate::source::SlackSource;
use slack_store::Store;
use std::ops::Deref;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

/// The title and the sentences of the question before a quit that would lose `count` texts.
/// `tries` counts the "Try again" presses that could not save them: each says something new.
pub fn quit_question(count: usize, tries: u32) -> (&'static str, String, Option<String>) {
    let texts = match count {
        1 => "Something you typed isn't".to_string(),
        // Drafts, unsent messages and message edits.
        n => format!("{n} things you typed aren't"),
    };
    (
        "Quit without saving?",
        format!("{texts} saved yet: the disk is full or can't be written."),
        match tries {
            0 => None,
            1 => Some("Tried again: it still can't be saved.".into()),
            n => Some(format!("Tried {n} times: it still can't be saved.")),
        },
    )
}

impl Core {
    /// Whether a quit could lose typed text, without asking the core thread: some is not on
    /// disk yet, or the cache is in trouble.
    pub fn text_at_risk(&self) -> bool {
        self.shared.troubled.load(Ordering::SeqCst) || self.shared.unsaved.texts() > 0
    }

    /// [`Core::flush_drafts`], then how many texts the disk refused. A core thread that does
    /// not answer counts only what the disk refused the direct write.
    pub fn flush_for_quit(&self) -> usize {
        match self.flush_within(self.quit_wait()) {
            (true, _) => self.shared.unwritten.load(Ordering::SeqCst),
            (false, left) => left,
        }
    }

    /// [`Core::flush_for_quit`] after "Try again". `None` when the core thread did not answer:
    /// then nothing says that all is written.
    pub fn flush_for_retry(&self) -> Option<usize> {
        let (answered, _) = self.flush_within(self.quit_wait());
        answered.then(|| self.shared.unwritten.load(Ordering::SeqCst))
    }

    /// How long a quit waits for the core thread.
    pub(super) fn quit_wait(&self) -> Duration {
        #[cfg(feature = "test-support")]
        if let Some(wait) = *self.shared.quit_wait.lock().unwrap() {
            return wait;
        }
        FLUSH_WAIT
    }

    /// Quits wait `wait` for the core thread, so that a slow runner answers in time.
    #[cfg(feature = "test-support")]
    #[doc(hidden)]
    pub fn set_quit_wait(&self, wait: Duration) {
        *self.shared.quit_wait.lock().unwrap() = Some(wait);
    }

    /// The demo cache takes no write from the next command on, as a disk that refuses.
    #[cfg(feature = "test-support")]
    #[doc(hidden)]
    pub fn refuse_writes(&self, on: bool) {
        *self.shared.refuse.lock().unwrap() = Some(on);
    }
}

impl Shared {
    /// Tries the unwritten texts once more: how many there are if `store` refuses.
    /// `store` is taken after the disk lock, as every writer does.
    pub(super) fn refused_texts<D: Deref<Target = Store>>(
        &self,
        store: impl FnOnce() -> D,
    ) -> usize {
        let _disk = self.unsaved.lock_disk();
        if self.signed_out.load(Ordering::SeqCst) {
            return 0;
        }
        match self.unsaved.write_into(&store()) {
            Err(e) if e.trouble().is_some() => self.unsaved.texts(),
            _ => 0,
        }
    }
}

/// The app quits: marks what leaving the window in front marks, and what is owed without its
/// second. Waits up to `wait` for Slack to take them, and those already on their way.
pub(super) async fn send_marks<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, wait: Duration) {
    windows::mark_read_here(ctx);
    let start = ctx.model.lock().unwrap().pay_all_marks();
    read_marks::send_wishes(ctx, start);
    read_marks::sent(ctx, wait).await;
}

/// What is left after a flush: drafts and edits, and messages the outbox did not take.
pub(super) fn count<S>(ctx: &Ctx<S>) -> usize {
    if ctx.signed_out() {
        return 0;
    }
    if ctx.disk.is_damaged() {
        ctx.unsaved().doubt_stored();
    }
    ctx.shared.refused_texts(|| ctx.store.lock().unwrap()) + outbox::unkept_texts(ctx)
}

#[cfg(test)]
mod tests;
