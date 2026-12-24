//! Counts the captures that still have a file to close, so quitting can wait for them.

use std::sync::{Arc, Condvar, Mutex, OnceLock, PoisonError};
use std::time::Duration;

#[derive(Clone, Default)]
pub struct OpenCaptures(Arc<(Mutex<usize>, Condvar)>);

impl OpenCaptures {
    /// The one every `Camera` counts in unless told otherwise.
    pub fn process() -> &'static Self {
        static ALL: OnceLock<OpenCaptures> = OnceLock::new();
        ALL.get_or_init(Self::default)
    }

    /// See `slack_camera::wait_idle`.
    pub fn wait_idle(&self, limit: Duration) -> bool {
        let (count, changed) = &*self.0;
        let count = count.lock().unwrap_or_else(PoisonError::into_inner);
        let (count, _) = changed
            .wait_timeout_while(count, limit, |n| *n > 0)
            .unwrap_or_else(PoisonError::into_inner);
        *count == 0
    }

    pub(crate) fn enter(&self) -> OpenGuard {
        *self.0.0.lock().unwrap_or_else(PoisonError::into_inner) += 1;
        OpenGuard(self.clone())
    }
}

/// Counts as one open capture until dropped.
pub(crate) struct OpenGuard(OpenCaptures);

impl Drop for OpenGuard {
    fn drop(&mut self) {
        let (count, changed) = &*self.0.0;
        *count.lock().unwrap_or_else(PoisonError::into_inner) -= 1;
        changed.notify_all();
    }
}
