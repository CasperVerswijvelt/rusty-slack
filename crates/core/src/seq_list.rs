//! A list the app takes from by `seq`: each entry has a larger one than every entry before
//! it, so several that arrive between two looks are all seen.

use std::sync::Arc;

pub(crate) struct SeqList<T> {
    list: Arc<Vec<T>>,
    last: u64,
}

impl<T> Default for SeqList<T> {
    fn default() -> Self {
        Self {
            list: Arc::default(),
            last: 0,
        }
    }
}

impl<T: Clone> SeqList<T> {
    /// Adds the entry `make` builds with its `seq`.
    pub fn push(&mut self, make: impl FnOnce(u64) -> T) {
        self.last += 1;
        Arc::make_mut(&mut self.list).push(make(self.last));
    }

    /// The same `Arc` when all stay.
    pub fn retain(&mut self, keep: impl Fn(&T) -> bool) {
        if !self.list.iter().all(&keep) {
            Arc::make_mut(&mut self.list).retain(|x| keep(x));
        }
    }

    pub fn list(&self) -> Arc<Vec<T>> {
        self.list.clone()
    }
}
