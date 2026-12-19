//! Images for the UI: avatars and previews. Maps a core `MediaKey` to a `rune::Image` handle.
//!
//! The view builds from `&State`, so the maps sit in `RefCell`s. A key that is needed and not
//! known is asked for once (`Command::LoadMedia`); `refresh` (every wake) turns the bytes that
//! arrived into images and forgets a request that core no longer knows (evicted, or dropped
//! before launch), so the next build asks again. A key that failed (core, or the decode) stays a
//! placeholder while core says `Failed`; core forgets the failure once its retry interval has
//! passed, and the next build that draws the key asks again. The app keeps no clock. Handles not drawn for a while go once their decoded size passes a budget; the next
//! draw loads them again from the bytes core still holds, in the same build, and only asks core
//! when it has none. A handle drawn in the last two draw epochs is never evicted: if the visible
//! set alone is over the budget, it stays over.

use rune::{GpuBudget, Image, ImageCache};
use slack_core::{Core, MediaKey, MediaState};
use std::cell::{Cell, RefCell};
use std::collections::hash_map::Entry;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

/// Decoded textures kept on the GPU across frames: a screenful of previews and avatars.
const GPU_RESIDENT: u64 = 128 * 1024 * 1024;
const GPU_VOLATILE: u64 = 64 * 1024 * 1024;
/// Decoded RGBA (width x height x 4) kept as handles before the least recently drawn go.
const IMAGE_BUDGET: usize = 64 * 1024 * 1024;

struct Loaded {
    img: Image,
    /// The draw tick it was last asked for: the LRU order.
    used: u64,
    /// The draw epoch it was last asked for.
    epoch: u64,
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
}

/// The decoder cache every workspace's [`Media`] decodes in: one per app.
pub(super) type SharedCache = Rc<RefCell<Option<ImageCache>>>;

/// One workspace's images. Each workspace owns its own, so two teams never mix keys (core media
/// keys are only unique within a team); they share the decoder cache.
pub(super) struct Media {
    cache: SharedCache,
    images: RefCell<HashMap<MediaKey, Loaded>>,
    pending: RefCell<HashMap<MediaKey, Ask>>,
    /// Keys that failed and have not loaded since, also while a retry runs.
    failed: RefCell<HashSet<MediaKey>>,
    generation: Cell<u64>,
    /// Counts draws: stamps `Loaded::used`.
    tick: Cell<u64>,
    /// Counts the wakes that followed a draw: a handle drawn in this or the previous one stays.
    epoch: Cell<u64>,
    drawn: Cell<bool>,
    budget: Cell<usize>,
}

impl Media {
    pub(super) fn new(cache: SharedCache) -> Self {
        Media {
            cache,
            images: RefCell::default(),
            pending: RefCell::default(),
            failed: RefCell::default(),
            generation: Cell::new(0),
            tick: Cell::new(0),
            epoch: Cell::new(0),
            drawn: Cell::new(false),
            budget: Cell::new(IMAGE_BUDGET),
        }
    }
}

impl Media {
    /// Installs the shared decoder cache. Every `Media` must then call [`Media::cache_changed`].
    pub(super) fn set_cache(&self, cache: ImageCache) {
        ImageCache::set_gpu_budget(Some(GpuBudget {
            resident: GPU_RESIDENT,
            volatile: GPU_VOLATILE,
        }));
        *self.cache.borrow_mut() = Some(cache);
        self.cache_changed();
    }

    /// The shared cache was replaced: bytes that arrived before it existed are taken next refresh.
    pub(super) fn cache_changed(&self) {
        self.generation.set(u64::MAX);
    }

    /// The image for `key` once it is decoded. Otherwise loads it from `state` (core's state of
    /// the key) when core holds the bytes, or asks for it, once (`send` runs then; `generation`
    /// is core's media generation), and gives `None`. A key core says failed is not asked for.
    pub(super) fn image(
        &self,
        generation: u64,
        key: &MediaKey,
        state: impl FnOnce() -> Option<MediaState>,
        send: impl FnOnce(),
    ) -> Option<Image> {
        let tick = self.tick.get() + 1;
        self.tick.set(tick);
        self.drawn.set(true);
        let epoch = self.epoch.get();
        if let Some(l) = self.images.borrow_mut().get_mut(key) {
            l.used = tick;
            l.epoch = epoch;
            return l.img.size().is_some().then(|| l.img.clone());
        }
        let state = state();
        if state == Some(MediaState::Failed) {
            return None;
        }
        if let Entry::Vacant(v) = self.pending.borrow_mut().entry(key.clone()) {
            // Core still has the bytes (evicted here only): no round trip, so no wake is needed.
            if let Some(cache) = &*self.cache.borrow()
                && let Some(MediaState::Ready(bytes)) = state
            {
                let img = cache.load(bytes);
                img.warm();
                self.failed.borrow_mut().remove(key);
                self.images.borrow_mut().insert(
                    key.clone(),
                    Loaded {
                        img,
                        used: tick,
                        epoch,
                    },
                );
                self.evict();
                return None;
            }
            // A failed key stays failed while its retry runs: callers keep the fallback.
            v.insert(Ask { generation });
            send();
        }
        None
    }

    /// Takes what core has finished since the last call. True when an image changed.
    pub(super) fn refresh(&self, core: &Core) -> bool {
        let mut changed = self.reap_decode_errors(core);
        if self.drawn.replace(false) {
            self.epoch.set(self.epoch.get() + 1);
        }
        let generation = core.media_generation();
        if self.pending.borrow().is_empty() && generation == self.generation.get() {
            self.evict();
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
                Some(MediaState::Failed) => {
                    self.failed.borrow_mut().insert(key.clone());
                    changed = true;
                    false
                }
                Some(MediaState::Ready(bytes)) => match &*cache {
                    Some(cache) => {
                        let img = cache.load(bytes);
                        img.warm();
                        let used = self.tick.get();
                        let epoch = self.epoch.get();
                        self.failed.borrow_mut().remove(key);
                        self.images
                            .borrow_mut()
                            .insert(key.clone(), Loaded { img, used, epoch });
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

    /// A handle whose decode failed is a failed key, reported to core: the placeholder stays.
    fn reap_decode_errors(&self, core: &Core) -> bool {
        let mut images = self.images.borrow_mut();
        let bad: Vec<MediaKey> = images
            .iter()
            .filter(|(_, l)| l.img.error().is_some())
            .map(|(k, _)| k.clone())
            .collect();
        for key in &bad {
            images.remove(key);
            self.failed.borrow_mut().insert(key.clone());
            core.media_decode_failed(key);
        }
        !bad.is_empty()
    }

    /// Drops the least recently drawn handles while the decoded total is over the budget. A
    /// handle drawn in this or the previous draw epoch stays, even over the budget.
    fn evict(&self) {
        let keep_from = self.epoch.get().saturating_sub(1);
        let mut images = self.images.borrow_mut();
        let mut total: usize = images.values().map(Loaded::bytes).sum();
        while total > self.budget.get() {
            let Some(key) = images
                .iter()
                .filter(|(_, l)| l.epoch < keep_from)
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
    #[cfg(feature = "test-support")]
    pub(super) fn size_of(&self, key: &MediaKey) -> Option<[u32; 2]> {
        self.images.borrow().get(key)?.img.size()
    }

    /// `key` failed and has not loaded since, even when its retry is under way.
    pub(super) fn has_failed(&self, key: &MediaKey) -> bool {
        self.failed.borrow().contains(key)
    }

    #[cfg(feature = "test-support")]
    pub(super) fn handles(&self) -> usize {
        self.images.borrow().len()
    }

    #[cfg(feature = "test-support")]
    pub(super) fn failed(&self) -> usize {
        self.failed.borrow().len()
    }

    #[cfg(feature = "test-support")]
    pub(super) fn set_budget(&self, bytes: usize) {
        self.budget.set(bytes);
        self.evict();
    }
}
