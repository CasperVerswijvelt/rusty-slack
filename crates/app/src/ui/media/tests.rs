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

/// Rune keys its cache by the limits too: a first-frame load and a full load of the same
/// bytes are two images, whichever came first.
#[test]
fn a_first_frame_load_is_apart_from_a_full_load() {
    let cache = ImageCache::new(Arc::new(|| {}));
    for px in [0, 44] {
        let bytes: Arc<[u8]> = gif(64, 5, px as usize).into();
        let still = load(&cache, bytes.clone(), px, true);
        still.wait().unwrap();
        let full = load(&cache, bytes.clone(), px, false);
        full.wait().unwrap();
        let again = load(&cache, bytes, px, true);
        again.wait().unwrap();
        assert_ne!(still.id(), full.id(), "{px}");
        assert!(full.is_animated() && !still.is_animated() && !again.is_animated());
        assert_eq!((still.frame_count(), full.frame_count()), (1, 5), "{px}");
    }
}

/// The budget counts every decoded animation frame, not just the first: a long GIF must not
/// pass as one image's worth of memory.
#[test]
fn animation_frames_count_against_the_budget() {
    let cache = ImageCache::new(Arc::new(|| {}));
    let img = load(&cache, gif(64, 40, 0).into(), 0, false);
    img.wait().unwrap();
    assert!(img.is_animated());
    let l = Loaded::new(img, 0, 0);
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
        let img = load(ic, gif(128, 30, n as usize).into(), 0, false);
        img.wait().unwrap();
        media
            .images
            .borrow_mut()
            .insert((MediaKey(format!("e{n}")), false), Loaded::new(img, n, 0));
    }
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
    let img = load(&cache, gif(400, 200, 0).into(), 0, false);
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
    let a = load(&cache, bytes.clone(), 0, false);
    a.wait().unwrap();
    let b = load(&cache, bytes, 0, false);
    b.wait().unwrap();
    let mut m = HashMap::new();
    for (k, img) in [("a", a), ("b", b)] {
        m.insert((MediaKey(k.into()), false), Loaded::new(img, 0, 0));
    }
    let one = m.values().next().unwrap().bytes();
    assert_eq!(held(&m), one);
}

/// A large still (6000 x 4000, 96 MB decoded) displays, within Rune's decode limit.
#[test]
fn large_still_displays_and_is_bounded() {
    let cache = ImageCache::new(Arc::new(|| {}));
    let img = load(&cache, gif_still(6000, 4000).into(), 0, false);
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
    media.image(
        &key,
        px,
        false,
        || Some(MediaState::Ready(bytes.clone())),
        || {},
    );
    let img = media.images.borrow()[&(key.clone(), false)].img.clone();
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
    let held = media.images.borrow()[&(key.clone(), false)].img.clone();
    assert!(held.is_animated());
    assert!(
        held.decoded_bytes() <= 3 * 44 * 44 * 4,
        "{}",
        held.decoded_bytes()
    );
    // The same size again does not decode again.
    assert_eq!(ask(&media, &bytes, 44), [44, 44]);
    assert_eq!(
        media.images.borrow()[&(key.clone(), false)].img.id(),
        held.id()
    );
    // 48 pt at 2x, or the same 22 pt at 3x: bigger than held, so decoded again.
    assert_eq!(ask(&media, &bytes, 96), [96, 96]);
    assert_eq!(ask(&media, &bytes, 66), [96, 96]);
    // Source size, as the viewer asks.
    assert_eq!(ask(&media, &bytes, 0), [128, 128]);
}

/// Animations off: a still draw reuses the full decode of a picture that does not move, but
/// not a smaller one than it draws. The small one shows until the sharp one lands.
#[test]
fn a_larger_still_draw_decodes_again() {
    let (media, bytes) = media_with(gif_still(128, 128));
    assert_eq!(ask(&media, &bytes, 44), [44, 44]);
    let key = MediaKey("k".into());
    let still = |px| {
        let state = || Some(MediaState::Ready(bytes.clone()));
        media.image(&key, px, true, state, || {})
    };
    assert!(still(96).is_some(), "never a gap");
    let img = media.images.borrow()[&(key.clone(), false)].img.clone();
    img.wait().unwrap();
    assert_eq!(still(96).unwrap().size(), Some([96, 96]));
    assert_eq!(still(44).unwrap().id(), img.id(), "and stays");
}

/// Asked at a second size before the first decode landed: what is shown is a decoded
/// picture or nothing (the initials), never an empty handle.
#[test]
fn never_shows_an_undecoded_stand_in() {
    let (media, bytes) = media_with(gif_still(128, 128));
    let key = MediaKey("k".into());
    let get = |px| {
        media.image(
            &key,
            px,
            false,
            || Some(MediaState::Ready(bytes.clone())),
            || {},
        )
    };
    get(44);
    let shown = get(96);
    assert!(shown.is_none_or(|i| i.size().is_some()));
    assert!(
        media.images.borrow()[&(key.clone(), false)]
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
    let id = media.images.borrow()[&(key.clone(), false)].img.id();
    assert_eq!(ask(&media, &bytes, 200), [64, 64]);
    assert_eq!(media.images.borrow()[&(key.clone(), false)].img.id(), id);
}

/// A playing GIF in a message keeps its source size: scaled, every frame is resampled as it
/// plays. Its first frame alone is scaled like any picture.
#[test]
fn a_gif_in_a_message_is_decoded_at_source() {
    let (media, bytes) = media_with(gif(128, 3, 0));
    let key = MediaKey("k".into());
    media.in_message(&key);
    assert_eq!(ask(&media, &bytes, 44), [128, 128]);
    let state = || Some(MediaState::Ready(bytes.clone()));
    media.set_playing(false);
    media.images.borrow_mut().clear();
    media.image(&key, 44, true, state, || {});
    let still = media.images.borrow()[&(key.clone(), true)].img.clone();
    assert_eq!(still.wait(), Ok([44, 44]));
}

/// The mark of a picture drawn in a message goes with its handle, so the marks do not pile up.
#[test]
fn an_evicted_handle_takes_its_message_mark_with_it() {
    let (media, bytes) = media_with(gif(128, 3, 0));
    let key = MediaKey("k".into());
    media.in_message(&key);
    ask(&media, &bytes, 44);
    media.window_gone(WinId::MAIN);
    media.set_budget(0);
    assert_eq!(media.handles(), 0);
    assert!(media.in_messages.borrow().is_empty());
}

/// What core holds for a key, and how often it was asked for it.
struct Held<'a> {
    media: &'a Media,
    asked: Cell<u32>,
}

impl Held<'_> {
    /// Draws `key` at `px` while core says `state`.
    fn draw(&self, px: u32, state: Option<MediaState>) -> Option<Image> {
        let key = MediaKey("k".into());
        let send = || self.asked.set(self.asked.get() + 1);
        self.media.image(&key, px, false, || state, send)
    }
}

/// A larger draw of a downscaled picture whose bytes core dropped asks for them once, showing
/// the small one until the large one is decoded.
#[test]
fn a_larger_draw_asks_for_dropped_bytes_once() {
    let (media, bytes) = media_with(gif_still(128, 128));
    assert_eq!(ask(&media, &bytes, 44), [44, 44]);
    let core = Held {
        media: &media,
        asked: Cell::new(0),
    };
    for _ in 0..3 {
        assert_eq!(core.draw(0, None).unwrap().size(), Some([44, 44]));
    }
    let loading = Some(MediaState::Loading);
    assert_eq!(core.draw(0, loading).unwrap().size(), Some([44, 44]));
    assert_eq!(core.asked.get(), 1);
    let slot = (MediaKey("k".into()), false);
    let waiting = media.arrived(&slot, 0, Some(MediaState::Ready(bytes.clone())));
    assert!(!waiting);
    let large = media.images.borrow()[&slot].img.clone();
    // Never the placeholder, landed or not.
    assert!(core.draw(0, None).is_some());
    large.wait().unwrap();
    assert_eq!(core.draw(0, None).unwrap().size(), Some([128, 128]));
    assert_eq!(core.asked.get(), 1);
}

/// When that fetch fails the small picture stays, and nothing asks again while core holds the
/// failure.
#[test]
fn a_failed_refetch_keeps_the_small_picture() {
    let (media, bytes) = media_with(gif_still(128, 128));
    assert_eq!(ask(&media, &bytes, 44), [44, 44]);
    let core = Held {
        media: &media,
        asked: Cell::new(0),
    };
    core.draw(0, None);
    let slot = (MediaKey("k".into()), false);
    assert!(!media.arrived(&slot, 0, Some(MediaState::Failed)));
    for _ in 0..3 {
        let shown = core.draw(0, Some(MediaState::Failed)).unwrap();
        assert_eq!(shown.size(), Some([44, 44]));
    }
    assert_eq!(core.asked.get(), 1);
    assert!(!media.has_failed(&slot.0), "there is a picture to show");
}

/// A picture that lands after its window closed was never on screen: the budget takes it. One
/// for a window still there stays until that window draws it.
#[test]
fn a_picture_for_a_closed_window_is_evicted() {
    for closed in [false, true] {
        let (media, bytes) = media_with(gif_still(64, 64));
        let key = MediaKey("k".into());
        media
            .drawn_in(WinId::FIRST)
            .image(&key, 44, false, || None, || {});
        if closed {
            media.window_gone(WinId::FIRST);
        }
        let slot = (key, false);
        assert!(!media.arrived(&slot, 44, Some(MediaState::Ready(bytes))));
        let img = media.images.borrow()[&slot].img.clone();
        img.wait().unwrap();
        media.set_budget(0);
        assert_eq!(media.handles(), usize::from(!closed), "closed: {closed}");
    }
}
