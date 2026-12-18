//! Images for the UI: avatars and previews. Maps a core `MediaKey` to a `rune::Image` handle.
//!
//! The view builds from `&State`, so the map sits in `RefCell`s. A key that is needed and not
//! known is asked for once (`Command::LoadMedia`); `refresh` (every wake) turns the bytes that
//! arrived into images and forgets a request that core no longer knows (evicted, or dropped
//! before launch), so the next build asks again. Failed keys stay placeholders.

use rune::{GpuBudget, Image, ImageCache};
use slack_core::{Command, Core, MediaKey, MediaState};
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};

/// Decoded textures kept on the GPU across frames: a screenful of previews and avatars.
const GPU_RESIDENT: u64 = 128 * 1024 * 1024;
const GPU_VOLATILE: u64 = 64 * 1024 * 1024;

#[derive(Default)]
pub(super) struct Media {
    cache: RefCell<Option<ImageCache>>,
    images: RefCell<HashMap<MediaKey, Image>>,
    /// Asked for, not yet ready or failed.
    pending: RefCell<HashSet<MediaKey>>,
    failed: RefCell<HashSet<MediaKey>>,
    generation: Cell<u64>,
    /// Every key asked for, in order (tests).
    asked: RefCell<Vec<MediaKey>>,
}

/// Decoded (or failed). `Image::is_ready` also waits for the GPU, which a headless run lacks.
fn decoded(img: &Image) -> bool {
    img.size().is_some() || img.error().is_some()
}

impl Media {
    pub(super) fn set_cache(&self, cache: ImageCache) {
        ImageCache::set_gpu_budget(Some(GpuBudget {
            resident: GPU_RESIDENT,
            volatile: GPU_VOLATILE,
        }));
        *self.cache.borrow_mut() = Some(cache);
        // Bytes that arrived before the cache existed.
        self.generation.set(u64::MAX);
    }

    /// The image for `key` once it is decoded. Otherwise asks for it, once, and gives `None`.
    pub(super) fn image(&self, core: Option<&Core>, key: &MediaKey) -> Option<Image> {
        if let Some(img) = self.images.borrow().get(key) {
            return decoded(img).then(|| img.clone());
        }
        if !self.failed.borrow().contains(key) && self.pending.borrow_mut().insert(key.clone()) {
            self.asked.borrow_mut().push(key.clone());
            if let Some(core) = core {
                core.send(Command::LoadMedia(key.clone()));
            }
        }
        None
    }

    /// Takes what core has finished since the last call. True when an image changed.
    pub(super) fn refresh(&self, core: &Core) -> bool {
        let generation = core.media_generation();
        if self.pending.borrow().is_empty() && generation == self.generation.get() {
            return false;
        }
        self.generation.set(generation);
        let mut changed = false;
        let cache = self.cache.borrow();
        let mut pending = self.pending.borrow_mut();
        pending.retain(|key| match core.media(key) {
            // Forgotten by core: asked again by the next build.
            None => false,
            Some(MediaState::Loading) => true,
            Some(MediaState::Failed) => {
                self.failed.borrow_mut().insert(key.clone());
                changed = true;
                false
            }
            Some(MediaState::Ready(bytes)) => match &*cache {
                Some(cache) => {
                    let img = cache.load(bytes);
                    img.warm();
                    self.images.borrow_mut().insert(key.clone(), img);
                    changed = true;
                    false
                }
                // No cache (headless): wait for one.
                None => true,
            },
        });
        changed
    }

    /// Every asked image is decoded or failed: a `--snap` waits for this.
    pub(super) fn settled(&self) -> bool {
        self.pending.borrow().is_empty() && self.images.borrow().values().all(decoded)
    }

    pub(super) fn asked(&self) -> Vec<MediaKey> {
        self.asked.borrow().clone()
    }
}
