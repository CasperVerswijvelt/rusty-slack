//! Images from Slack (avatars, previews, custom emoji): a loader that dedups requests, keeps
//! encoded bytes in a memory LRU (16 MB beside a disk cache, else 64 MB; the newest one stays
//! even when it is larger) and on disk (ruling 3), and file downloads (ruling 6).

mod clips;
mod disk;
mod download;
mod folder;
mod open;
mod queue;

pub use clips::{ClipKey, ClipLoad, ClipLoadState};
pub(crate) use clips::{
    Clips, cancel as cancel_clip, load as load_clip, lose as lose_clip,
    lose_message as lose_clip_message, next_seq,
};
pub(crate) use disk::{DiskCache, Pinned};
pub use download::DownloadState;
pub(crate) use download::PartGuard;
pub(crate) use download::open_folder as open_downloads_folder;
pub(crate) use download::start as download;
pub(crate) use download::start_file as download_file;
pub(crate) use download::{downloadable, start_all as download_all};
pub(crate) use download::{find_file, some_names};
pub(crate) use download::{open as open_download, restore as restore_downloads};
pub use folder::{DownloadFolder, FolderRow, Resolved, folder_name_ok};
pub use open::{OpenAction, Opener};

use crate::idle::counted_blocking;
use crate::pdf::PdfDraw;
use crate::source::SlackSource;
use crate::sync::Ctx;
use slack_api::is_html;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::time::Instant;

/// Disk cache size before the oldest files go.
pub const DEFAULT_CACHE_CAP: u64 = 300 * 1024 * 1024;
/// Encoded bytes kept in memory when they are nowhere else (the demo, no cache folder).
pub const DEFAULT_MEMORY_CAP: usize = 64 * 1024 * 1024;
/// The most kept in memory when the disk cache holds them too.
const DISK_MEMORY_CAP: usize = 16 * 1024 * 1024;
/// Media fetches in flight at once.
const FETCHES: usize = 6;
/// A failed key is fetched again only after this long; each further failure doubles it.
pub const RETRY_AFTER: Duration = Duration::from_secs(60);
/// The longest wait between fetches of a key that keeps failing.
const RETRY_MAX: Duration = Duration::from_secs(30 * 60);
/// Largest image accepted.
pub(crate) const MEDIA_MAX: usize = 16 * 1024 * 1024;

/// An image: its URL, or `demo:<name>` for generated demo media.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct MediaKey(pub String);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MediaState {
    Loading,
    /// Encoded image bytes (PNG, JPEG, GIF and so on).
    Ready(Arc<[u8]>),
    Failed,
}

/// Where media and downloads go.
#[derive(Debug, Clone)]
pub struct MediaOptions {
    /// The disk cache; `None` keeps media in memory only.
    pub cache_dir: Option<PathBuf>,
    /// Where clips go without a `cache_dir` (the demo); with neither, no clip loads.
    pub clip_dir: Option<PathBuf>,
    pub cache_cap_bytes: u64,
    /// Encoded bytes kept in memory before the least recently used go. With a disk cache never
    /// more than 16 MB: what goes is read again from disk, off the UI thread.
    pub memory_cap_bytes: usize,
    /// Where downloads are saved; with no folder every download fails.
    pub downloads: DownloadFolder,
    /// What opens a downloaded file; the system's by default.
    pub opener: Opener,
    /// What draws the pages of a PDF; the system's by default.
    pub pdf: PdfDraw,
}

impl From<Option<PathBuf>> for DownloadFolder {
    fn from(default: Option<PathBuf>) -> Self {
        DownloadFolder::new(default)
    }
}

impl Default for MediaOptions {
    fn default() -> Self {
        MediaOptions {
            cache_dir: None,
            clip_dir: None,
            cache_cap_bytes: DEFAULT_CACHE_CAP,
            memory_cap_bytes: DEFAULT_MEMORY_CAP,
            downloads: DownloadFolder::default(),
            opener: Opener::default(),
            pdf: PdfDraw::default(),
        }
    }
}

enum Slot {
    Loading,
    /// `used`: the access tick, for the LRU.
    Ready {
        bytes: Arc<[u8]>,
        used: u64,
    },
    /// Due a retry `delay` after `at`.
    Failed {
        at: Instant,
        delay: Duration,
    },
    /// Bytes that never decode, fetched twice: failed for the rest of the run.
    Undecodable,
}

#[derive(Default)]
struct Slots {
    map: HashMap<MediaKey, Slot>,
    /// Bytes held by `Ready` slots.
    bytes: usize,
    tick: u64,
    /// Keys whose bytes the UI could not decode once already.
    undecodable: HashSet<MediaKey>,
    /// The wait after the last failure of keys that keep failing; gone on success.
    delays: HashMap<MediaKey, Duration>,
}

/// Media state shared by the core and the UI thread.
pub(crate) struct MediaCache {
    slots: Mutex<Slots>,
    generation: AtomicU64,
    /// Counts the times failed keys were forgotten: the UI then draws them again.
    retries: AtomicU64,
    fetches: Arc<queue::FetchQueue>,
    /// Numbers the asks and the draws of waiting keys: the highest one fetches next.
    asks: AtomicU64,
    memory_cap: usize,
    disk: Option<Arc<DiskCache>>,
    /// `disk`, or a folder for clips and PDFs alone.
    pub(crate) clips: Option<Arc<DiskCache>>,
    pub downloads: DownloadFolder,
    pub opener: Opener,
    pub pdf: PdfDraw,
}

impl MediaCache {
    pub fn new(opts: MediaOptions) -> Self {
        let open = |dir| Arc::new(DiskCache::new(dir, opts.cache_cap_bytes));
        let disk = opts.cache_dir.map(open);
        MediaCache {
            slots: Mutex::default(),
            generation: AtomicU64::new(0),
            retries: AtomicU64::new(0),
            fetches: queue::FetchQueue::new(FETCHES),
            asks: AtomicU64::new(0),
            memory_cap: match &disk {
                Some(_) => opts.memory_cap_bytes.min(DISK_MEMORY_CAP),
                None => opts.memory_cap_bytes,
            },
            clips: disk.clone().or_else(|| opts.clip_dir.map(open)),
            disk,
            downloads: opts.downloads,
            opener: opts.opener,
            pdf: opts.pdf,
        }
    }

    /// The state of `key`, `None` when never asked for, dropped from memory, or failed longer
    /// than its retry wait ago (it may be asked for again).
    pub fn get(&self, key: &MediaKey) -> Option<MediaState> {
        let mut s = self.slots.lock().unwrap();
        s.tick += 1;
        let tick = s.tick;
        Some(match s.map.get_mut(key)? {
            Slot::Loading => MediaState::Loading,
            Slot::Ready { bytes, used } => {
                *used = tick;
                MediaState::Ready(bytes.clone())
            }
            Slot::Failed { at, delay } if at.elapsed() < *delay => MediaState::Failed,
            Slot::Failed { .. } => return None,
            Slot::Undecodable => MediaState::Failed,
        })
    }

    pub fn generation(&self) -> u64 {
        self.generation.load(Ordering::SeqCst)
    }

    pub fn retries(&self) -> u64 {
        self.retries.load(Ordering::SeqCst)
    }

    /// Sign-out: nothing is read from or written to disk any more, so a fetch still in flight
    /// cannot recreate the team's folder once it is deleted. Memory still serves.
    pub fn close(&self) {
        for disk in self.disk.iter().chain(&self.clips) {
            disk.close();
        }
    }

    /// Marks `key` loading; false when it is loading, ready, or failed less than its retry
    /// wait ago.
    pub(crate) fn begin(&self, key: &MediaKey) -> bool {
        let mut s = self.slots.lock().unwrap();
        let idle = match s.map.get(key) {
            None => true,
            Some(Slot::Failed { at, delay }) => at.elapsed() >= *delay,
            Some(_) => false,
        };
        if idle {
            s.map.insert(key.clone(), Slot::Loading);
        }
        idle
    }

    /// Drops the bytes held for `key`, as the memory cap would (tests).
    #[cfg(feature = "test-support")]
    pub fn forget(&self, key: &MediaKey) {
        let mut s = self.slots.lock().unwrap();
        if let Some(Slot::Ready { bytes, .. }) = s.map.remove(key) {
            s.bytes -= bytes.len();
        }
    }

    /// The fetches waiting for a slot (tests).
    #[cfg(feature = "test-support")]
    pub fn fetches_waiting(&self) -> usize {
        self.fetches.queued().len()
    }

    /// The keys waiting for a fetch slot, the next one first (tests).
    #[cfg(feature = "test-support")]
    pub fn fetch_queue(&self) -> Vec<MediaKey> {
        self.fetches.queued()
    }

    /// Takes every free fetch slot until the answer is dropped (tests).
    #[cfg(feature = "test-support")]
    pub fn hold_fetches(&self) -> Box<dyn std::any::Any + Send> {
        Box::new(self.fetches.hold())
    }

    /// [`MediaCache::get`] for a draw of `key`: one still waiting for a fetch slot goes next.
    pub fn draw(&self, key: &MediaKey) -> Option<MediaState> {
        let state = self.get(key);
        if state == Some(MediaState::Loading) {
            let ask = self.asks.fetch_add(1, Ordering::Relaxed);
            self.fetches.renew(key, ask);
        }
        state
    }

    /// Records that the UI could not decode the bytes held for `key`: it fails like a fetch.
    /// The disk copy goes too, else every retry would read the same bytes back. The second
    /// time it fails for good: the image is not downloaded again (up to [`MEDIA_MAX`]) on
    /// every retry while it is drawn.
    pub fn decode_failed(&self, key: &MediaKey) {
        if let Some(disk) = &self.disk {
            disk.remove(&key.0);
        }
        let again = !self.slots.lock().unwrap().undecodable.insert(key.clone());
        self.finish(key, None);
        if again {
            self.slots
                .lock()
                .unwrap()
                .map
                .insert(key.clone(), Slot::Undecodable);
        }
    }

    /// The UI decoded the bytes of `key`: its decode strike is gone.
    pub fn decoded(&self, key: &MediaKey) {
        self.slots.lock().unwrap().undecodable.remove(key);
    }

    /// Forgets the failed keys that are due, so the UI asks again for those it draws; true
    /// when it dropped any (the caller wakes the UI). A zero `min_age` (the link is back) drops
    /// every failed key and resets the backoff; otherwise a key goes once it failed `min_age`
    /// and its own wait ago.
    pub fn retry_failed(&self, min_age: Duration) -> bool {
        let mut s = self.slots.lock().unwrap();
        let before = s.map.len();
        s.map.retain(|_, v| match v {
            Slot::Failed { at, delay } => {
                let due = if min_age.is_zero() {
                    Duration::ZERO
                } else {
                    min_age.max(*delay)
                };
                at.elapsed() < due
            }
            _ => true,
        });
        let any = s.map.len() != before;
        if min_age.is_zero() {
            s.delays.clear();
        }
        drop(s);
        if any {
            self.retries.fetch_add(1, Ordering::SeqCst);
            self.generation.fetch_add(1, Ordering::SeqCst);
        }
        any
    }

    /// Makes every failure due a retry (tests).
    #[cfg(feature = "test-support")]
    pub fn expire_failures(&self) {
        let old = Instant::now()
            .checked_sub(RETRY_MAX * 2)
            .expect("clock is past the retry interval");
        for slot in self.slots.lock().unwrap().map.values_mut() {
            if let Slot::Failed { at, .. } = slot {
                *at = old;
            }
        }
    }

    /// Stores the outcome, drops the least recently used bytes over the memory cap (never
    /// `key` itself) and bumps the generation.
    fn finish(&self, key: &MediaKey, bytes: Option<Arc<[u8]>>) {
        let mut s = self.slots.lock().unwrap();
        s.tick += 1;
        let slot = match bytes {
            Some(bytes) => {
                s.delays.remove(key);
                s.bytes += bytes.len();
                Slot::Ready {
                    bytes,
                    used: s.tick,
                }
            }
            None => {
                let delay = s
                    .delays
                    .get(key)
                    .map_or(RETRY_AFTER, |d| (*d * 2).min(RETRY_MAX));
                s.delays.insert(key.clone(), delay);
                Slot::Failed {
                    at: Instant::now(),
                    delay,
                }
            }
        };
        if let Some(Slot::Ready { bytes, .. }) = s.map.insert(key.clone(), slot) {
            s.bytes -= bytes.len();
        }
        if s.bytes > self.memory_cap {
            let mut ready: Vec<(u64, MediaKey)> = s
                .map
                .iter()
                .filter_map(|(k, v)| match v {
                    Slot::Ready { used, .. } if k != key => Some((*used, k.clone())),
                    _ => None,
                })
                .collect();
            ready.sort_unstable_by_key(|r| r.0);
            for (_, k) in ready {
                if s.bytes <= self.memory_cap {
                    break;
                }
                if let Some(Slot::Ready { bytes, .. }) = s.map.remove(&k) {
                    s.bytes -= bytes.len();
                }
            }
        }
        drop(s);
        self.generation.fetch_add(1, Ordering::SeqCst);
    }
}

/// Deletes the part files a crash or a hard kill left in the team's folder.
pub(crate) async fn remove_old_parts<S: SlackSource + 'static>(ctx: Arc<Ctx<S>>) {
    if let Some(disk) = ctx.media().clips.clone() {
        let _ = counted_blocking(move || disk.remove_old_parts()).await;
    }
}

/// Every [`RETRY_AFTER`]: forgets the failed images that are due and wakes the UI, which
/// asks again for those it draws. No wake while nothing failed. Ends on sign-out.
pub(crate) async fn retry_ticks<S: SlackSource + 'static>(ctx: Arc<Ctx<S>>) {
    loop {
        tokio::time::sleep(RETRY_AFTER).await;
        if *ctx.stop.borrow() {
            return;
        }
        if ctx.media().retry_failed(RETRY_AFTER) {
            ctx.wake();
        }
    }
}

/// Loads `key`, already marked loading by [`MediaCache::begin`] when it was sent. Once done,
/// bumps the media generation and wakes the UI; the view is not republished.
pub(crate) fn request<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, key: MediaKey) {
    let ask = ctx.media().asks.fetch_add(1, Ordering::Relaxed);
    let ctx = ctx.clone();
    tokio::spawn(async move {
        let bytes = load(&ctx, &key, ask).await;
        ctx.media().finish(&key, bytes);
        ctx.wake();
    });
}

/// From disk, else from the source (stored on disk then), waiting for a fetch slot as the ask
/// numbered `ask`. `None` when it failed or is not an image.
async fn load<S: SlackSource + 'static>(
    ctx: &Ctx<S>,
    key: &MediaKey,
    ask: u64,
) -> Option<Arc<[u8]>> {
    // A pending file's preview: its own bytes, never the network or the disk cache.
    if crate::uploads::is_local(key) {
        return crate::sync::local_media(ctx, key).await;
    }
    let media = ctx.media();
    if let Some(disk) = media.disk.clone() {
        let k = key.0.clone();
        if let Ok(Some(bytes)) = counted_blocking(move || disk.read(&k)).await {
            return Some(bytes.into());
        }
    }
    let fetched = {
        let _turn = media.fetches.turn(key, ask).await?;
        ctx.source.get_media(&key.0, MEDIA_MAX).await.ok()?
    };
    if fetched.bytes.is_empty() || is_html(fetched.content_type.as_deref()) {
        return None;
    }
    let bytes: Arc<[u8]> = fetched.bytes.into();
    if let Some(disk) = media.disk.clone() {
        let (k, b) = (key.0.clone(), bytes.clone());
        // A cache that cannot be written only costs a refetch later.
        let _ = counted_blocking(move || disk.write(&k, &b)).await;
    }
    Some(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cache(cap: usize) -> MediaCache {
        MediaCache::new(MediaOptions {
            memory_cap_bytes: cap,
            ..MediaOptions::default()
        })
    }

    fn put(c: &MediaCache, name: &str, len: usize) {
        let key = MediaKey(name.into());
        assert!(c.begin(&key));
        c.finish(&key, Some(vec![0; len].into()));
    }

    fn ready(c: &MediaCache, name: &str) -> bool {
        matches!(c.get(&MediaKey(name.into())), Some(MediaState::Ready(_)))
    }

    #[test]
    fn memory_lru_evicts_oldest() {
        let c = cache(250);
        put(&c, "a", 100);
        put(&c, "b", 100);
        // Using `a` makes `b` the oldest.
        assert!(ready(&c, "a"));
        put(&c, "c", 100);
        assert!(!ready(&c, "b"));
        assert!(ready(&c, "a") && ready(&c, "c"));
        assert_eq!(c.slots.lock().unwrap().bytes, 200);
        // Larger than the cap on its own: everything else goes, the new key stays.
        put(&c, "big", 300);
        assert!(ready(&c, "big"));
        assert!(!ready(&c, "a") && !ready(&c, "c"));
        assert_eq!(c.slots.lock().unwrap().bytes, 300);
    }

    /// With a disk cache to give them back, fewer bytes stay in memory after many pictures; a
    /// picture over the cap on its own is still served.
    #[test]
    fn a_disk_cache_keeps_less_in_memory() {
        let dir = tempfile::tempdir().unwrap();
        let c = MediaCache::new(MediaOptions {
            cache_dir: Some(dir.path().into()),
            ..MediaOptions::default()
        });
        for n in 0..100 {
            put(&c, &format!("p{n}"), 1 << 20);
        }
        assert!(c.slots.lock().unwrap().bytes <= DISK_MEMORY_CAP);
        assert!(ready(&c, "p99"));
        put(&c, "big", DISK_MEMORY_CAP + 1);
        assert!(ready(&c, "big"));
        assert_eq!(c.slots.lock().unwrap().bytes, DISK_MEMORY_CAP + 1);
    }

    fn fail(c: &MediaCache, key: &MediaKey) {
        assert!(c.begin(key));
        c.finish(key, None);
    }

    /// A key that keeps failing waits twice as long each time, up to the cap; success and a
    /// reconnect start it over.
    #[tokio::test(start_paused = true)]
    async fn failures_back_off_until_success_or_reconnect() {
        let c = cache(1000);
        let k = MediaKey("a".into());
        let wait = |c: &MediaCache, secs: u64| match c.slots.lock().unwrap().map.get(&k) {
            Some(Slot::Failed { delay, .. }) => assert_eq!(*delay, Duration::from_secs(secs)),
            _ => panic!("not failed"),
        };
        fail(&c, &k);
        wait(&c, 60);
        tokio::time::advance(RETRY_AFTER).await;
        assert!(c.retry_failed(RETRY_AFTER));
        fail(&c, &k);
        wait(&c, 120);
        // The timer's minimum age is not enough while the key's own wait runs.
        tokio::time::advance(RETRY_AFTER).await;
        assert!(!c.retry_failed(RETRY_AFTER));
        tokio::time::advance(RETRY_AFTER).await;
        assert!(c.retry_failed(RETRY_AFTER));
        for _ in 0..8 {
            c.finish(&k, None);
        }
        wait(&c, 30 * 60);
        // A reconnect drops it at once and resets the wait.
        assert!(c.retry_failed(Duration::ZERO));
        fail(&c, &k);
        wait(&c, 60);
        // A success resets it too.
        assert!(c.retry_failed(Duration::ZERO));
        assert!(c.begin(&k));
        c.finish(&k, Some(vec![0].into()));
        c.finish(&k, None);
        wait(&c, 60);
    }

    #[test]
    fn memory_lru_replacement_keeps_count() {
        let c = cache(1000);
        put(&c, "a", 100);
        put(&c, "b", 50);
        // A retried key replaces its bytes; a failure frees them.
        let a = MediaKey("a".into());
        c.finish(&a, Some(vec![0; 300].into()));
        assert_eq!(c.slots.lock().unwrap().bytes, 350);
        c.finish(&a, None);
        assert_eq!(c.slots.lock().unwrap().bytes, 50);
        assert_eq!(c.get(&a), Some(MediaState::Failed));
    }
}
