//! Images for the UI: avatars and previews. Maps a core `MediaKey` to a `rune::Image` handle.
//!
//! The view builds from `&State`, so the maps sit in `RefCell`s. A key that is needed and not
//! known is asked for once (`Command::LoadMedia`); `refresh` (every wake) turns the bytes that
//! arrived into images and forgets a request that core no longer knows (evicted, or dropped
//! before launch), so the next build asks again. A key that failed (core, or the decode) stays a
//! placeholder until core's retry interval has passed, then the next build that draws it asks
//! again. Handles not drawn for a while go once their decoded size passes a budget; the next
//! draw loads them again from core.

use rune::{GpuBudget, Image, ImageCache};
use slack_core::{Core, MEDIA_RETRY_AFTER, MediaKey, MediaState};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::time::Instant;

/// Decoded textures kept on the GPU across frames: a screenful of previews and avatars.
const GPU_RESIDENT: u64 = 128 * 1024 * 1024;
const GPU_VOLATILE: u64 = 64 * 1024 * 1024;
/// Decoded RGBA (width x height x 4) kept as handles before the least recently drawn go.
const IMAGE_BUDGET: usize = 64 * 1024 * 1024;

struct Loaded {
    img: Image,
    /// The draw tick it was last asked for: the LRU order.
    used: u64,
}

impl Loaded {
    /// Decoded, or failed to decode.
    fn done(&self) -> bool {
        self.img.size().is_some() || self.img.error().is_some()
    }

    /// Decoded RGBA, estimated from the size; 0 until known.
    fn bytes(&self) -> usize {
        self.img
            .size()
            .map_or(0, |[w, h]| w as usize * h as usize * 4)
    }
}

/// A key asked for and not yet decoded.
struct Ask {
    /// Core's media generation when it was asked: until it changes core may not have seen it.
    generation: u64,
    /// Asked again after a failure: core still says `Failed` until it has seen the ask.
    retry: bool,
}

pub(super) struct Media {
    cache: RefCell<Option<ImageCache>>,
    images: RefCell<HashMap<MediaKey, Loaded>>,
    pending: RefCell<HashMap<MediaKey, Ask>>,
    /// Failed keys and when.
    failed: RefCell<HashMap<MediaKey, Instant>>,
    generation: Cell<u64>,
    /// Counts draws: stamps `Loaded::used`.
    tick: Cell<u64>,
    budget: Cell<usize>,
}

impl Default for Media {
    fn default() -> Self {
        Media {
            cache: RefCell::default(),
            images: RefCell::default(),
            pending: RefCell::default(),
            failed: RefCell::default(),
            generation: Cell::new(0),
            tick: Cell::new(0),
            budget: Cell::new(IMAGE_BUDGET),
        }
    }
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

    /// The image for `key` once it is decoded. Otherwise asks for it, once (`send` runs then;
    /// `generation` is core's media generation), and gives `None`.
    pub(super) fn image(
        &self,
        generation: u64,
        key: &MediaKey,
        send: impl FnOnce(),
    ) -> Option<Image> {
        let tick = self.tick.get() + 1;
        self.tick.set(tick);
        if let Some(l) = self.images.borrow_mut().get_mut(key) {
            l.used = tick;
            return l.img.size().is_some().then(|| l.img.clone());
        }
        let retry = match self.failed.borrow().get(key) {
            Some(at) if at.elapsed() < MEDIA_RETRY_AFTER => return None,
            Some(_) => true,
            None => false,
        };
        if let Entry::Vacant(v) = self.pending.borrow_mut().entry(key.clone()) {
            v.insert(Ask { generation, retry });
            self.failed.borrow_mut().remove(key);
            send();
        }
        None
    }

    /// Takes what core has finished since the last call. True when an image changed.
    pub(super) fn refresh(&self, core: &Core) -> bool {
        let mut changed = self.reap_decode_errors();
        let generation = core.media_generation();
        if self.pending.borrow().is_empty() && generation == self.generation.get() {
            return changed;
        }
        self.generation.set(generation);
        let cache = self.cache.borrow();
        let mut pending = self.pending.borrow_mut();
        pending.retain(|key, ask| {
            // Core has not necessarily seen the ask yet while its generation has not moved.
            let unseen = generation == ask.generation;
            match core.media(key) {
                // Forgotten by core: asked again by the next build.
                None => unseen,
                Some(MediaState::Loading) => true,
                Some(MediaState::Failed) if ask.retry && unseen => true,
                Some(MediaState::Failed) => {
                    self.failed.borrow_mut().insert(key.clone(), Instant::now());
                    changed = true;
                    false
                }
                Some(MediaState::Ready(bytes)) => match &*cache {
                    Some(cache) => {
                        let img = cache.load(bytes);
                        img.warm();
                        let used = self.tick.get();
                        self.images
                            .borrow_mut()
                            .insert(key.clone(), Loaded { img, used });
                        changed = true;
                        false
                    }
                    // No cache (headless): wait for one.
                    None => true,
                },
            }
        });
        drop(pending);
        self.evict();
        changed
    }

    /// A handle whose decode failed is a failed key: the placeholder stays.
    fn reap_decode_errors(&self) -> bool {
        let mut images = self.images.borrow_mut();
        let bad: Vec<MediaKey> = images
            .iter()
            .filter(|(_, l)| l.img.error().is_some())
            .map(|(k, _)| k.clone())
            .collect();
        for key in &bad {
            images.remove(key);
            self.failed.borrow_mut().insert(key.clone(), Instant::now());
        }
        !bad.is_empty()
    }

    /// Drops the least recently drawn handles while the decoded total is over the budget, never
    /// the last one.
    fn evict(&self) {
        let mut images = self.images.borrow_mut();
        let mut total: usize = images.values().map(Loaded::bytes).sum();
        while total > self.budget.get() && images.len() > 1 {
            let Some(key) = images
                .iter()
                .min_by_key(|(_, l)| l.used)
                .map(|(k, _)| k.clone())
            else {
                break;
            };
            if let Some(l) = images.remove(&key) {
                total -= l.bytes();
            }
        }
    }

    /// Nothing is waiting on core or the decoder: a `--snap` waits for this.
    pub(super) fn settled(&self) -> bool {
        self.pending.borrow().is_empty() && self.images.borrow().values().all(Loaded::done)
    }

    /// Decoded size of `key`'s handle, when it has one (tests).
    pub(super) fn size_of(&self, key: &MediaKey) -> Option<[u32; 2]> {
        self.images.borrow().get(key)?.img.size()
    }

    pub(super) fn handles(&self) -> usize {
        self.images.borrow().len()
    }

    pub(super) fn failed(&self) -> usize {
        self.failed.borrow().len()
    }

    pub(super) fn set_budget(&self, bytes: usize) {
        self.budget.set(bytes);
        self.evict();
    }
}
