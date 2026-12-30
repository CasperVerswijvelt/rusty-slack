//! Images for the UI: avatars and previews. Maps a core `MediaKey` to a `rune::Image` handle.
//!
//! The view builds from `&State`, so the maps sit in `RefCell`s. A key that is needed and not
//! known is asked for once (`Command::LoadMedia`), and every later draw asks core its state, which
//! moves a fetch still waiting to the front; `refresh` (every wake) turns the bytes that
//! arrived into images and forgets a request that core no longer knows (evicted, or dropped
//! before launch), so the next build asks again. A key that failed (core, or the decode) stays a
//! placeholder while core says `Failed`; core forgets the failure once its retry interval has
//! passed, and the next build that draws the key asks again. The app keeps no clock. Handles not drawn for a while go once their decoded size passes a budget; the next
//! draw loads them again from the bytes core still holds, in the same build, and only asks core
//! when it has none. A handle a window drew in its last two draw epochs is never evicted (one that
//! is not drawn, covered or unchanged, keeps what it shows): if the visible sets alone are over
//! the budget, it stays over.
//!
//! A draw may give the size it needs in device pixels (`px`; 0 is the source's own size, as the
//! large view and the icons ask). The decode is downscaled to the largest `px` asked for so far,
//! frames of an animation too, and a larger ask decodes again from the bytes core holds, or asks
//! core for them once when it dropped them; the smaller picture shows until the larger one lands.
//! A source smaller than `px` is never upscaled. A GIF playing in a message is the exception: it
//! keeps its source size, since a scaled one that streams resamples every frame as it plays.
//!
//! A still draw holds the first frame alone, as its own handle beside the full one. It shows
//! until the full one has landed, and a full decode that turns out not to move serves both.

use super::windows::WinId;
use rune::{GpuBudget, Image, ImageCache, ImageLimits, Pixels};
use slack_core::{Core, MediaKey, MediaState};
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

/// Decoded textures kept on the GPU across frames: a screenful of previews and avatars.
const GPU_RESIDENT: u64 = 128 * 1024 * 1024;
const GPU_VOLATILE: u64 = 64 * 1024 * 1024;
/// Decoded bytes (every animation frame and mip level, see `Loaded::bytes`) kept as handles
/// before the least recently drawn go. One image over the budget on its own stays while drawn.
/// Less would lower the footprint a long scroll leaves (48 MB: a second pass through a picture
/// channel costs 22% more instructions; 32 MB: 31%), see docs/measurements.md.
const IMAGE_BUDGET: usize = 64 * 1024 * 1024;
/// An animation whose decoded frames pass this streams (first frame, the encoded bytes and two
/// decoded frames) instead of holding every frame.
const ANIMATION_EAGER: u64 = 4 * 1024 * 1024;

/// Decodes `bytes` to at most `px` pixels on the long side (0: the source's size): big
/// animations stream (never all frames at once). Stills keep Rune's own decode limit (256 MiB),
/// so a large photo still shows; it goes with the budget when not drawn.
fn load(cache: &ImageCache, bytes: std::sync::Arc<[u8]>, px: u32, still: bool) -> Image {
    let limits = ImageLimits::new()
        .with_stream_animations_over(ANIMATION_EAGER)
        .with_first_frame_only(still);
    match px {
        0 => cache.load_with_limits(bytes, limits),
        px => cache.load_scaled_with_limits(bytes, px as f32, 1.0, limits),
    }
}

/// A handle's key: the media key, and whether only its first frame is decoded.
type Slot = (MediaKey, bool);

struct Loaded {
    img: Image,
    /// The draw tick it was last asked for: the LRU order.
    used: u64,
    /// The windows that asked for it, each with its draw epoch then.
    seen: Vec<(WinId, u64)>,
    /// The longest side `img` was decoded for, in pixels; 0 is the source's size.
    px: u32,
    /// The previous, smaller decode, shown until `img` has landed after a larger ask.
    prev: Option<Image>,
}

impl Loaded {
    fn new(img: Image, used: u64, px: u32) -> Self {
        Loaded {
            img,
            used,
            seen: Vec::new(),
            px,
            prev: None,
        }
    }

    fn see(&mut self, (win, epoch): (WinId, u64)) {
        match self.seen.iter_mut().find(|s| s.0 == win) {
            Some(seen) => seen.1 = epoch,
            None => self.seen.push((win, epoch)),
        }
    }

    /// A draw of `px` pixels needs a bigger decode: this one is downscaled below it, and the
    /// source has more pixels than it holds.
    fn too_small_for(&self, px: u32) -> bool {
        self.px != 0
            && (px == 0 || px > self.px)
            && self.img.size().is_none_or(|[w, h]| w.max(h) >= self.px)
    }

    /// Takes `img`, decoded for `px`: what is shown stays until it has landed.
    fn replace(&mut self, img: Image, px: u32) {
        let old = std::mem::replace(&mut self.img, img);
        // Only a decoded picture can stand in: an empty one would hide the initials.
        if old.size().is_some() {
            self.prev = Some(old);
        }
        self.px = px;
    }

    /// The decoded picture, else the smaller one it replaces.
    fn shown(&mut self) -> Option<Image> {
        if self.img.size().is_some() {
            self.prev = None;
            Some(self.img.clone())
        } else {
            self.prev.clone()
        }
    }

    /// Decoded, or failed to decode.
    fn done(&self) -> bool {
        self.img.size().is_some() || self.img.error().is_some()
    }

    /// Decoded bytes held: every animation frame and mip level count, not just the first
    /// frame (`width x height x 4`, the floor); 0 until known.
    fn bytes(&self) -> usize {
        self.img.size().map_or(0, |[w, h]| {
            (w as usize * h as usize * 4).max(self.img.decoded_bytes())
        })
    }
}

/// One handle held: its key, decoded size, counted bytes and frames.
#[cfg(feature = "test-support")]
pub struct HeldImage {
    pub key: MediaKey,
    pub size: Option<[u32; 2]>,
    pub bytes: usize,
    pub frames: usize,
}

/// Decoded bytes the handles hold: handles that share one decode (same `Image::id`) count once.
fn held(images: &HashMap<Slot, Loaded>) -> usize {
    let mut seen = HashSet::new();
    images
        .values()
        .filter(|l| seen.insert(l.img.id()))
        .map(Loaded::bytes)
        .sum()
}

/// The decoder cache every workspace's [`Media`] decodes in: one per app.
pub(super) type SharedCache = Rc<RefCell<Option<ImageCache>>>;

/// One workspace's images. Each workspace owns its own, so two teams never mix keys (core media
/// keys are only unique within a team); they share the decoder cache.
pub(super) struct Media {
    cache: SharedCache,
    images: RefCell<HashMap<Slot, Loaded>>,
    /// Keys asked for, with the `px` they were asked at.
    pending: RefCell<HashMap<Slot, u32>>,
    /// Keys drawn playing in a message: a GIF among them is decoded at source size. Kept while
    /// the key has a handle or is waited for.
    in_messages: RefCell<HashSet<MediaKey>>,
    /// Keys that failed and have not loaded since, also while a retry runs.
    failed: RefCell<HashSet<MediaKey>>,
    /// Keys whose bytes failed to decode: core is told when they decode after all.
    struck: RefCell<HashSet<MediaKey>>,
    generation: Cell<u64>,
    /// Counts draws: stamps `Loaded::used`.
    tick: Cell<u64>,
    /// The window that draws now.
    win: Cell<WinId>,
    /// Per window, the wakes that followed a draw of it, and whether one has not been counted.
    draws: RefCell<HashMap<WinId, (u64, bool)>>,
    /// Core's count of forgotten failures, as last seen.
    retries: Cell<u64>,
    budget: Cell<usize>,
}

impl Media {
    pub(super) fn new(cache: SharedCache) -> Self {
        Media {
            cache,
            images: RefCell::default(),
            pending: RefCell::default(),
            in_messages: RefCell::default(),
            failed: RefCell::default(),
            struck: RefCell::default(),
            generation: Cell::new(0),
            tick: Cell::new(0),
            win: Cell::default(),
            draws: RefCell::default(),
            retries: Cell::new(0),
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

    /// The draws from here on are window `win`'s.
    pub(super) fn drawn_in(&self, win: WinId) -> &Self {
        self.win.set(win);
        self
    }

    /// Window `win` closed: what it showed may go.
    pub(super) fn window_gone(&self, win: WinId) {
        self.draws.borrow_mut().remove(&win);
    }

    /// The window that draws and its epoch. Only for a draw: it makes the window's entry.
    fn stamp(&self) -> (WinId, u64) {
        let win = self.win.get();
        (win, self.draws.borrow_mut().entry(win).or_default().0)
    }

    /// `key` is drawn playing in a message.
    pub(super) fn in_message(&self, key: &MediaKey) {
        let mut keys = self.in_messages.borrow_mut();
        if !keys.contains(key) {
            keys.insert(key.clone());
        }
    }

    /// Starts decoding `bytes` for `slot`, asked at `px`: the image and the `px` it was made for.
    fn decode(
        &self,
        cache: &ImageCache,
        slot: &Slot,
        bytes: std::sync::Arc<[u8]>,
        px: u32,
    ) -> (Image, u32) {
        let (key, still) = slot;
        let whole = !still && bytes.starts_with(b"GIF8") && self.in_messages.borrow().contains(key);
        let px = if whole { 0 } else { px };
        let img = load(cache, bytes, px, *still);
        img.warm();
        (img, px)
    }

    /// The image for `key` once it is decoded, for a draw of `px` device pixels (0: source size),
    /// its first frame alone when `still`. A full draw shows the still until it has landed.
    /// Otherwise loads it from `state` (core's state of the key) when core holds the bytes, or
    /// asks for it, once (`send` runs then), and gives `None`. A key core says failed is not asked
    /// for.
    pub(super) fn image(
        &self,
        key: &MediaKey,
        px: u32,
        still: bool,
        state: impl FnOnce() -> Option<MediaState>,
        send: impl FnOnce(),
    ) -> Option<Image> {
        if still && self.loaded(key).is_some_and(|i| !i.is_animated()) {
            // A larger draw decodes it again there.
            return self.slot((key.clone(), false), px, state, send);
        }
        self.slot((key.clone(), still), px, state, send)
            .or_else(|| (!still).then(|| self.touch(&(key.clone(), true)))?)
    }

    fn slot(
        &self,
        slot: Slot,
        px: u32,
        state: impl FnOnce() -> Option<MediaState>,
        send: impl FnOnce(),
    ) -> Option<Image> {
        let key = &slot.0;
        let tick = self.tick.get() + 1;
        self.tick.set(tick);
        let stamp = self.stamp();
        self.draws.borrow_mut().entry(stamp.0).or_default().1 = true;
        if let Some(l) = self.images.borrow_mut().get_mut(&slot) {
            l.used = tick;
            l.see(stamp);
            if l.too_small_for(px) {
                match state() {
                    Some(MediaState::Ready(bytes)) => {
                        if let Some(cache) = &*self.cache.borrow() {
                            let (img, px) = self.decode(cache, &slot, bytes, px);
                            l.replace(img, px);
                        }
                    }
                    // A failed key waits for core's retry.
                    Some(MediaState::Failed) => {}
                    None | Some(MediaState::Loading) => self.ask(slot.clone(), px, send),
                }
            }
            return l.shown();
        }
        let state = state();
        if state == Some(MediaState::Failed) {
            return None;
        }
        if !self.pending.borrow().contains_key(&slot) {
            // Core still has the bytes (evicted here only): no round trip, so no wake is needed.
            if let Some(cache) = &*self.cache.borrow()
                && let Some(MediaState::Ready(bytes)) = state
            {
                let (img, px) = self.decode(cache, &slot, bytes, px);
                self.failed.borrow_mut().remove(key);
                let mut l = Loaded::new(img, tick, px);
                l.see(stamp);
                self.images.borrow_mut().insert(slot.clone(), l);
                self.evict();
                return None;
            }
            // A failed key stays failed while its retry runs: callers keep the fallback.
            self.ask(slot, px, send);
        }
        None
    }

    /// Waits for `slot` at `px`; `send` asks core, unless its other decode already did.
    fn ask(&self, slot: Slot, px: u32, send: impl FnOnce()) {
        let mut pending = self.pending.borrow_mut();
        if pending.contains_key(&slot) {
            return;
        }
        let asked = pending.contains_key(&(slot.0.clone(), !slot.1));
        pending.insert(slot, px);
        drop(pending);
        if !asked {
            send();
        }
    }

    /// Takes core's state of a slot waited for at `px`; true while it has to wait.
    fn arrived(&self, slot: &Slot, px: u32, state: Option<MediaState>) -> bool {
        let key = &slot.0;
        match state {
            // Forgotten by core (it records an ask when it is sent): asked again by the next
            // build.
            None => false,
            Some(MediaState::Loading) => true,
            Some(MediaState::Failed) => {
                // With a smaller decode in hand there is still a picture to show.
                if !self.images.borrow().contains_key(slot) {
                    self.failed.borrow_mut().insert(key.clone());
                }
                false
            }
            Some(MediaState::Ready(bytes)) => {
                // No cache (headless): wait for one.
                let cache = self.cache.borrow();
                let Some(cache) = &*cache else { return true };
                self.failed.borrow_mut().remove(key);
                let used = self.tick.get();
                // Not a draw: a window that closed stays closed, and the picture unstamped.
                let win = self.win.get();
                let stamp = self.draws.borrow().get(&win).map(|d| (win, d.0));
                let mut images = self.images.borrow_mut();
                let decode = || self.decode(cache, slot, bytes, px);
                match images.get_mut(slot) {
                    Some(l) if l.too_small_for(px) => {
                        let (img, px) = decode();
                        l.replace(img, px);
                    }
                    Some(_) => {}
                    None => {
                        let (img, px) = decode();
                        let mut l = Loaded::new(img, used, px);
                        if let Some(stamp) = stamp {
                            l.see(stamp);
                        }
                        images.insert(slot.clone(), l);
                    }
                }
                false
            }
        }
    }

    /// Takes straight RGBA pixels of `size` into `target`, off the UI thread; `target` shows
    /// what it had until then. False without a decoder (a headless run).
    pub(super) fn upload(
        &self,
        target: &Pixels,
        size: (u32, u32),
        rgba: std::sync::Arc<[u8]>,
    ) -> bool {
        let cache = self.cache.borrow();
        if let Some(cache) = &*cache {
            cache.rgba_into(target, size.0, size.1, rgba);
        }
        cache.is_some()
    }

    /// The image for `key` when it is already decoded here: no load is asked for.
    pub(super) fn loaded(&self, key: &MediaKey) -> Option<Image> {
        self.touch(&(key.clone(), false))
    }

    /// A slot's decoded image, counted as drawn.
    fn touch(&self, slot: &Slot) -> Option<Image> {
        let tick = self.tick.get() + 1;
        self.tick.set(tick);
        let mut images = self.images.borrow_mut();
        let l = images.get_mut(slot)?;
        l.used = tick;
        l.see(self.stamp());
        l.shown()
    }

    /// The animation switch moved: the decodes it no longer draws go. Turned off, a full one
    /// that does not move stays, for the stills.
    pub(super) fn set_playing(&self, play: bool) {
        self.images.borrow_mut().retain(|(_, still), l| {
            if play {
                !*still
            } else {
                *still || !l.img.is_animated()
            }
        });
    }

    /// Takes what core has finished since the last call. True when a window may draw something
    /// else for it: a picture came, one waited for ended without, or failures were forgotten.
    pub(super) fn refresh(&self, core: &Core) -> bool {
        let mut changed = self.reap_decode_errors(core);
        for (epoch, drawn) in self.draws.borrow_mut().values_mut() {
            *epoch += u64::from(std::mem::take(drawn));
        }
        let retries = core.media_retries();
        changed |= self.retries.replace(retries) != retries;
        let generation = core.media_generation();
        if self.pending.borrow().is_empty() && generation == self.generation.get() {
            self.evict();
            return changed;
        }
        self.generation.set(generation);
        let mut pending = self.pending.borrow_mut();
        pending.retain(|slot, px| {
            let waiting = self.arrived(slot, *px, core.media(&slot.0));
            changed |= !waiting;
            waiting
        });
        drop(pending);
        self.evict();
        changed
    }

    /// A handle whose decode failed is a failed key, reported to core: the placeholder stays.
    fn reap_decode_errors(&self, core: &Core) -> bool {
        let mut images = self.images.borrow_mut();
        let bad: HashSet<MediaKey> = images
            .iter()
            .filter(|(_, l)| l.img.error().is_some())
            .map(|((k, _), _)| k.clone())
            .collect();
        images.retain(|(k, _), _| !bad.contains(k));
        for key in &bad {
            self.failed.borrow_mut().insert(key.clone());
            core.media_decode_failed(key);
            self.struck.borrow_mut().insert(key.clone());
        }
        self.struck.borrow_mut().retain(|key| {
            let decoded = [false, true].iter().any(|still| {
                let slot = (key.clone(), *still);
                images.get(&slot).is_some_and(|l| l.img.size().is_some())
            });
            if decoded {
                core.media_decoded(key);
            }
            !decoded
        });
        !bad.is_empty()
    }

    /// Drops the least recently drawn handles while the decoded total is over the budget. A
    /// handle a window drew in this or its previous draw epoch stays, even over the budget.
    fn evict(&self) {
        let draws = self.draws.borrow();
        let kept = |l: &Loaded| {
            l.seen.iter().any(|(win, seen)| {
                let now = draws.get(win).and_then(|d| d.0.checked_sub(*seen));
                now.is_some_and(|age| age <= 1)
            })
        };
        let mut images = self.images.borrow_mut();
        let mut total = held(&images);
        let held_before = images.len();
        while total > self.budget.get() {
            let Some(key) = images
                .iter()
                .filter(|(_, l)| !kept(l))
                .min_by_key(|(_, l)| l.used)
                .map(|(k, _)| k.clone())
            else {
                break;
            };
            images.remove(&key);
            total = held(&images);
        }
        if images.len() < held_before {
            let pending = self.pending.borrow();
            self.in_messages.borrow_mut().retain(|key| {
                [false, true].iter().any(|still| {
                    let slot = (key.clone(), *still);
                    images.contains_key(&slot) || pending.contains_key(&slot)
                })
            });
        }
    }

    /// Nothing is waiting on core or the decoder: a `--snap` waits for this.
    pub(super) fn settled(&self) -> bool {
        self.pending.borrow().is_empty() && self.images.borrow().values().all(Loaded::done)
    }

    /// Decoded size of `key`'s handle, when it has one (tests).
    #[cfg(feature = "test-support")]
    pub(super) fn size_of(&self, key: &MediaKey) -> Option<[u32; 2]> {
        let images = self.images.borrow();
        let full = images.get(&(key.clone(), false));
        full.or_else(|| images.get(&(key.clone(), true)))?
            .img
            .size()
    }

    /// Whether the full and the first-frame decode held of `key` are animated (tests).
    #[cfg(feature = "test-support")]
    pub(super) fn variants_of(&self, key: &MediaKey) -> (Option<bool>, Option<bool>) {
        let images = self.images.borrow();
        let of = |still| {
            let l = images.get(&(key.clone(), still))?;
            Some(l.img.is_animated())
        };
        (of(false), of(true))
    }

    /// `key` failed and has not loaded since, even when its retry is under way.
    pub(super) fn has_failed(&self, key: &MediaKey) -> bool {
        self.failed.borrow().contains(key)
    }

    /// Every handle held, and the decoded bytes the budget counts for them (the picture bench).
    #[cfg(feature = "test-support")]
    pub(super) fn held_handles(&self) -> (usize, Vec<HeldImage>) {
        let images = self.images.borrow();
        let each = images.iter().map(|((key, _), l)| HeldImage {
            key: key.clone(),
            size: l.img.size(),
            bytes: l.bytes(),
            frames: l.img.frame_count(),
        });
        (held(&images), each.collect())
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

#[cfg(test)]
mod tests;
