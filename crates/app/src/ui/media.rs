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
//!
//! A draw may give the size it needs in device pixels (`px`; 0 is the source's own size, for
//! attachments and the viewer). The decode is downscaled to the largest `px` asked for so far,
//! frames of an animation too, and a larger ask decodes again from the bytes core holds (the
//! smaller picture shows until it lands). A source smaller than `px` is never upscaled.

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
const IMAGE_BUDGET: usize = 64 * 1024 * 1024;
/// An animation whose decoded frames pass this streams (first frame, the encoded bytes and two
/// decoded frames) instead of holding every frame.
const ANIMATION_EAGER: u64 = 4 * 1024 * 1024;

/// Decodes `bytes` to at most `px` pixels on the long side (0: the source's size): big
/// animations stream (never all frames at once). Stills keep Rune's own decode limit (256 MiB),
/// so a large photo still shows; it goes with the budget when not drawn.
fn load(cache: &ImageCache, bytes: std::sync::Arc<[u8]>, px: u32) -> Image {
    let limits = ImageLimits::new().with_stream_animations_over(ANIMATION_EAGER);
    match px {
        0 => cache.load_with_limits(bytes, limits),
        px => cache.load_scaled_with_limits(bytes, px as f32, 1.0, limits),
    }
}

struct Loaded {
    img: Image,
    /// The draw tick it was last asked for: the LRU order.
    used: u64,
    /// The draw epoch it was last asked for.
    epoch: u64,
    /// The longest side `img` was decoded for, in pixels; 0 is the source's size.
    px: u32,
    /// The previous, smaller decode, shown until `img` has landed after a larger ask.
    prev: Option<Image>,
}

impl Loaded {
    fn new(img: Image, used: u64, epoch: u64, px: u32) -> Self {
        Loaded {
            img,
            used,
            epoch,
            px,
            prev: None,
        }
    }

    /// A draw of `px` pixels needs a bigger decode: this one is downscaled below it, and the
    /// source has more pixels than it holds.
    fn too_small_for(&self, px: u32) -> bool {
        self.px != 0
            && (px == 0 || px > self.px)
            && self.img.size().is_none_or(|[w, h]| w.max(h) >= self.px)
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

/// Decoded bytes the handles hold: handles that share one decode (same `Image::id`) count once.
fn held(images: &HashMap<MediaKey, Loaded>) -> usize {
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
    images: RefCell<HashMap<MediaKey, Loaded>>,
    /// Keys asked for, with the `px` they were asked at.
    pending: RefCell<HashMap<MediaKey, u32>>,
    /// Keys that failed and have not loaded since, also while a retry runs.
    failed: RefCell<HashSet<MediaKey>>,
    /// Keys whose bytes failed to decode: core is told when they decode after all.
    struck: RefCell<HashSet<MediaKey>>,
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
            struck: RefCell::default(),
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

    /// The image for `key` once it is decoded, for a draw of `px` device pixels (0: source size).
    /// Otherwise loads it from `state` (core's state of the key) when core holds the bytes, or
    /// asks for it, once (`send` runs then), and gives `None`. A key core says failed is not asked
    /// for.
    pub(super) fn image(
        &self,
        key: &MediaKey,
        px: u32,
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
            if l.too_small_for(px)
                && let Some(cache) = &*self.cache.borrow()
                && let Some(MediaState::Ready(bytes)) = state()
            {
                let img = load(cache, bytes, px);
                img.warm();
                // Only a decoded picture can stand in: an empty one would hide the initials.
                let old = std::mem::replace(&mut l.img, img);
                l.prev = old.size().is_some().then_some(old);
                l.px = px;
            }
            return l.shown();
        }
        let state = state();
        if state == Some(MediaState::Failed) {
            return None;
        }
        if !self.pending.borrow().contains_key(key) {
            // Core still has the bytes (evicted here only): no round trip, so no wake is needed.
            if let Some(cache) = &*self.cache.borrow()
                && let Some(MediaState::Ready(bytes)) = state
            {
                let img = load(cache, bytes, px);
                img.warm();
                self.failed.borrow_mut().remove(key);
                self.images
                    .borrow_mut()
                    .insert(key.clone(), Loaded::new(img, tick, epoch, px));
                self.evict();
                return None;
            }
            // A failed key stays failed while its retry runs: callers keep the fallback.
            self.pending.borrow_mut().insert(key.clone(), px);
            send();
        }
        None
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
        let tick = self.tick.get() + 1;
        self.tick.set(tick);
        let mut images = self.images.borrow_mut();
        let l = images.get_mut(key)?;
        l.used = tick;
        l.epoch = self.epoch.get();
        l.shown()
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
        pending.retain(|key, px| {
            match core.media(key) {
                // Forgotten by core (it records an ask when it is sent): asked again by the
                // next build.
                None => false,
                Some(MediaState::Loading) => true,
                Some(MediaState::Failed) => {
                    self.failed.borrow_mut().insert(key.clone());
                    changed = true;
                    false
                }
                Some(MediaState::Ready(bytes)) => match &*cache {
                    Some(cache) => {
                        let img = load(cache, bytes, *px);
                        img.warm();
                        let used = self.tick.get();
                        let epoch = self.epoch.get();
                        self.failed.borrow_mut().remove(key);
                        self.images
                            .borrow_mut()
                            .insert(key.clone(), Loaded::new(img, used, epoch, *px));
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
            self.struck.borrow_mut().insert(key.clone());
        }
        self.struck.borrow_mut().retain(|key| {
            let decoded = images.get(key).is_some_and(|l| l.img.size().is_some());
            if decoded {
                core.media_decoded(key);
            }
            !decoded
        });
        !bad.is_empty()
    }

    /// Drops the least recently drawn handles while the decoded total is over the budget. A
    /// handle drawn in this or the previous draw epoch stays, even over the budget.
    fn evict(&self) {
        let keep_from = self.epoch.get().saturating_sub(1);
        let mut images = self.images.borrow_mut();
        let mut total = held(&images);
        while total > self.budget.get() {
            let Some(key) = images
                .iter()
                .filter(|(_, l)| l.epoch < keep_from)
                .min_by_key(|(_, l)| l.used)
                .map(|(k, _)| k.clone())
            else {
                break;
            };
            images.remove(&key);
            total = held(&images);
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    /// An animated GIF of `frames` frames, `side` x `side` pixels.
    fn gif(side: u16, frames: u8, seed: usize) -> Vec<u8> {
        let mut out = Vec::new();
        let mut enc = gif::Encoder::new(&mut out, side, side, &[0, 0, 0, 255, 255, 255]).unwrap();
        for i in 0..frames {
            let mut px = vec![0u8; side as usize * side as usize];
            px[i as usize + seed] = 1;
            let f = gif::Frame {
                width: side,
                height: side,
                buffer: px.into(),
                ..gif::Frame::default()
            };
            enc.write_frame(&f).unwrap();
        }
        drop(enc);
        out
    }

    /// A one-frame GIF of `w` x `h` pixels.
    fn gif_still(w: u16, h: u16) -> Vec<u8> {
        let mut out = Vec::new();
        let mut enc = gif::Encoder::new(&mut out, w, h, &[0, 0, 0, 255, 255, 255]).unwrap();
        let f = gif::Frame {
            width: w,
            height: h,
            buffer: vec![0u8; w as usize * h as usize].into(),
            ..gif::Frame::default()
        };
        enc.write_frame(&f).unwrap();
        drop(enc);
        out
    }

    /// The budget counts every decoded animation frame, not just the first: a long GIF must not
    /// pass as one image's worth of memory.
    #[test]
    fn animation_frames_count_against_the_budget() {
        let cache = ImageCache::new(Arc::new(|| {}));
        let img = load(&cache, gif(64, 40, 0).into(), 0);
        img.wait().unwrap();
        assert!(img.is_animated());
        let l = Loaded::new(img, 0, 0, 0);
        assert!(l.bytes() >= 40 * 64 * 64 * 4, "counted {}", l.bytes());
    }

    /// Many distinct animated images (a custom emoji set) stay under the decoded budget.
    #[test]
    fn evict_bounds_decoded_animation_memory() {
        let cache: SharedCache = Rc::new(RefCell::new(Some(ImageCache::new(Arc::new(|| {})))));
        let media = Media::new(cache.clone());
        let ic = cache.borrow();
        let ic = ic.as_ref().unwrap();
        for n in 0..120 {
            // 128 x 128 x 30 frames: about 2 MB decoded each, 240 MB in all.
            let img = load(ic, gif(128, 30, n as usize).into(), 0);
            img.wait().unwrap();
            media
                .images
                .borrow_mut()
                .insert(MediaKey(format!("e{n}")), Loaded::new(img, n, 0, 0));
        }
        media.epoch.set(10);
        media.evict();
        let held: usize = media
            .images
            .borrow()
            .values()
            .map(|l| l.img.decoded_bytes())
            .sum();
        assert!(held <= IMAGE_BUDGET, "{held} decoded bytes held");
    }

    /// One animation bigger than the whole budget does not decode whole.
    #[test]
    fn huge_animation_stays_within_the_budget() {
        let cache = ImageCache::new(Arc::new(|| {}));
        // 400 x 400 x 200 frames: 128 MB decoded eagerly.
        let img = load(&cache, gif(400, 200, 0).into(), 0);
        assert!(img.wait().is_ok(), "decodes");
        assert!(
            img.decoded_bytes() <= IMAGE_BUDGET,
            "{} decoded bytes held",
            img.decoded_bytes()
        );
    }

    /// Two handles on one decode count once.
    #[test]
    fn shared_decode_counts_once() {
        let cache = ImageCache::new(Arc::new(|| {}));
        let bytes: Arc<[u8]> = gif(64, 10, 0).into();
        let a = load(&cache, bytes.clone(), 0);
        a.wait().unwrap();
        let b = load(&cache, bytes, 0);
        b.wait().unwrap();
        let mut m = HashMap::new();
        for (k, img) in [("a", a), ("b", b)] {
            m.insert(MediaKey(k.into()), Loaded::new(img, 0, 0, 0));
        }
        let one = m.values().next().unwrap().bytes();
        assert_eq!(held(&m), one);
    }

    /// A large still (6000 x 4000, 96 MB decoded) displays, within Rune's decode limit.
    #[test]
    fn large_still_displays_and_is_bounded() {
        let cache = ImageCache::new(Arc::new(|| {}));
        let img = load(&cache, gif_still(6000, 4000).into(), 0);
        assert_eq!(img.wait(), Ok([6000, 4000]));
        assert!(img.decoded_bytes() <= 256 * 1024 * 1024);
    }

    /// A `Media` with a decoder cache, and `bytes` as what core holds for every key.
    fn media_with(bytes: Vec<u8>) -> (Media, Arc<[u8]>) {
        let cache: SharedCache = Rc::new(RefCell::new(Some(ImageCache::new(Arc::new(|| {})))));
        (Media::new(cache), bytes.into())
    }

    /// Asks for `key` at `px`, then waits for what is held to land: its decoded size.
    fn ask(media: &Media, bytes: &Arc<[u8]>, px: u32) -> [u32; 2] {
        let key = MediaKey("k".into());
        media.image(&key, px, || Some(MediaState::Ready(bytes.clone())), || {});
        let img = media.images.borrow()[&key].img.clone();
        img.wait().unwrap()
    }

    /// A 128 x 128 emoji drawn at 22 pt on a 2x screen holds 44 px, its frames too, not 128.
    /// A larger draw of it, or a larger scale, decodes again and is sharp; a smaller one after
    /// that keeps the sharp decode.
    #[test]
    fn decode_follows_the_largest_draw() {
        let (media, bytes) = media_with(gif(128, 3, 0));
        assert_eq!(ask(&media, &bytes, 44), [44, 44]);
        let key = MediaKey("k".into());
        let held = media.images.borrow()[&key].img.clone();
        assert!(held.is_animated());
        assert!(
            held.decoded_bytes() <= 3 * 44 * 44 * 4,
            "{}",
            held.decoded_bytes()
        );
        // The same size again does not decode again.
        assert_eq!(ask(&media, &bytes, 44), [44, 44]);
        assert_eq!(media.images.borrow()[&key].img.id(), held.id());
        // 48 pt at 2x, or the same 22 pt at 3x: bigger than held, so decoded again.
        assert_eq!(ask(&media, &bytes, 96), [96, 96]);
        assert_eq!(ask(&media, &bytes, 66), [96, 96]);
        // Source size, as the viewer asks.
        assert_eq!(ask(&media, &bytes, 0), [128, 128]);
    }

    /// Asked at a second size before the first decode landed: what is shown is a decoded
    /// picture or nothing (the initials), never an empty handle.
    #[test]
    fn never_shows_an_undecoded_stand_in() {
        let (media, bytes) = media_with(gif_still(128, 128));
        let key = MediaKey("k".into());
        let get = |px| media.image(&key, px, || Some(MediaState::Ready(bytes.clone())), || {});
        get(44);
        let shown = get(96);
        assert!(shown.is_none_or(|i| i.size().is_some()));
        assert!(
            media.images.borrow()[&key]
                .prev
                .as_ref()
                .is_none_or(|p| p.size().is_some())
        );
    }

    /// A source smaller than the draw is decoded once at its own size, never upscaled.
    #[test]
    fn small_source_is_not_decoded_again() {
        let (media, bytes) = media_with(gif_still(64, 64));
        assert_eq!(ask(&media, &bytes, 100), [64, 64]);
        let key = MediaKey("k".into());
        let id = media.images.borrow()[&key].img.id();
        assert_eq!(ask(&media, &bytes, 200), [64, 64]);
        assert_eq!(media.images.borrow()[&key].img.id(), id);
    }
}
