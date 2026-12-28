//! The model behind its lock, as one window sees it.

use crate::model::{Model, Slot};
use std::ops::{Deref, DerefMut};
use std::sync::{Arc, LockResult, Mutex, MutexGuard, PoisonError};

/// Locks the model with the conversation of its window as the open one. The swap lives as long
/// as the lock, so what a task does after an await still lands in its own window.
pub(crate) struct ModelHandle {
    model: Arc<Mutex<Model>>,
    /// `None`: the main window.
    slot: Option<Slot>,
}

impl ModelHandle {
    pub fn new(model: Model) -> Self {
        ModelHandle {
            model: Arc::new(Mutex::new(model)),
            slot: None,
        }
    }

    pub fn at(&self, slot: Option<Slot>) -> Self {
        ModelHandle {
            model: self.model.clone(),
            slot,
        }
    }

    /// The channel of its window; `None` for the main one.
    pub fn window(&self) -> Option<&str> {
        self.slot.as_ref().map(|s| s.channel.as_str())
    }

    pub fn lock(&self) -> LockResult<ModelGuard<'_>> {
        match self.model.lock() {
            Ok(m) => Ok(self.enter(m)),
            Err(e) => Err(PoisonError::new(self.enter(e.into_inner()))),
        }
    }

    fn enter<'a>(&self, mut m: MutexGuard<'a, Model>) -> ModelGuard<'a> {
        if let Some(slot) = &self.slot {
            m.enter(slot);
        }
        ModelGuard(m)
    }

    /// Locks it as the main window sees it.
    pub fn lock_main(&self) -> LockResult<MutexGuard<'_, Model>> {
        self.model.lock()
    }
}

pub(crate) struct ModelGuard<'a>(MutexGuard<'a, Model>);

impl Deref for ModelGuard<'_> {
    type Target = Model;

    fn deref(&self) -> &Model {
        &self.0
    }
}

impl DerefMut for ModelGuard<'_> {
    fn deref_mut(&mut self) -> &mut Model {
        &mut self.0
    }
}

impl Drop for ModelGuard<'_> {
    fn drop(&mut self) {
        self.0.leave();
    }
}
