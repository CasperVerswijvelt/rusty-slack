//! A quit while text the user typed cannot be written, because the disk refuses it: the UI asks
//! before it goes. A slow core thread and other data (read marks, choices) never hold a quit.

use super::{Core, Ctx, FLUSH_WAIT, Shared};
use crate::outbox;
use slack_store::Store;
use std::ops::Deref;
use std::sync::atomic::Ordering;

/// The title and the sentences of the question before a quit that would lose `count` texts.
/// `again` once "Try again" found the disk still refusing.
pub fn quit_question(count: usize, again: bool) -> (&'static str, String, Option<&'static str>) {
    let texts = match count {
        1 => "1 text you typed isn't".to_string(),
        n => format!("{n} texts you typed aren't"),
    };
    (
        "Some text isn't saved",
        format!("{texts} saved yet: the disk is full or can't be written."),
        again.then_some("Tried again: it still can't be saved."),
    )
}

impl Core {
    /// Whether a quit could lose typed text, without asking the core thread: some is not on
    /// disk yet, or the cache is in trouble.
    pub fn text_at_risk(&self) -> bool {
        self.shared.troubled.load(Ordering::SeqCst) || self.shared.unsaved.texts() > 0
    }

    /// [`Core::flush_drafts`], then how many texts the disk refused. A core thread that does
    /// not answer counts only what a full disk refused the direct write.
    pub fn flush_for_quit(&self) -> usize {
        match self.flush_within(FLUSH_WAIT) {
            (true, _) => self.shared.unwritten.load(Ordering::SeqCst),
            (false, left) => left,
        }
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

/// What is left after a flush: drafts and edits, and messages the outbox did not take.
pub(super) fn count<S>(ctx: &Ctx<S>) -> usize {
    if ctx.signed_out() {
        return 0;
    }
    ctx.shared.refused_texts(|| ctx.store.lock().unwrap()) + outbox::unkept_texts(ctx)
}

#[cfg(test)]
mod tests;
