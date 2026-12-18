//! Images from Slack (avatars, previews, custom emoji): a loader that dedups requests, keeps
//! encoded bytes in a memory LRU and on disk (ruling 3), and file downloads (ruling 6).

mod disk;
mod download;

pub use download::DownloadState;
pub(crate) use download::start as download;

use crate::source::SlackSource;
use crate::sync::Ctx;
use disk::DiskCache;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::Semaphore;
use tokio::time::Instant;

/// Disk cache size before the oldest files go.
pub const DEFAULT_CACHE_CAP: u64 = 300 * 1024 * 1024;
/// Encoded bytes kept in memory.
const MEMORY_CAP: usize = 64 * 1024 * 1024;
/// Media fetches in flight at once.
const FETCHES: usize = 6;
/// A failed key is fetched again only after this long.
const RETRY_AFTER: Duration = Duration::from_secs(60);
/// Largest image accepted.
const MEDIA_MAX: usize = 16 * 1024 * 1024;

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
    pub cache_cap_bytes: u64,
    /// Where downloads are saved; `None` makes every download fail.
    pub downloads_dir: Option<PathBuf>,
}

impl Default for MediaOptions {
    fn default() -> Self {
        MediaOptions {
            cache_dir: None,
            cache_cap_bytes: DEFAULT_CACHE_CAP,
            downloads_dir: None,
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
    Failed {
        at: Instant,
    },
}

#[derive(Default)]
struct Slots {
    map: HashMap<MediaKey, Slot>,
    /// Bytes held by `Ready` slots.
    bytes: usize,
    tick: u64,
}

/// Media state shared by the core and the UI thread.
pub(crate) struct MediaCache {
    slots: Mutex<Slots>,
    generation: AtomicU64,
    fetches: Arc<Semaphore>,
    disk: Option<Arc<DiskCache>>,
    pub downloads_dir: Option<PathBuf>,
}

impl MediaCache {
    pub fn new(opts: MediaOptions) -> Self {
        MediaCache {
            slots: Mutex::default(),
            generation: AtomicU64::new(0),
            fetches: Arc::new(Semaphore::new(FETCHES)),
            disk: opts
                .cache_dir
                .map(|dir| Arc::new(DiskCache::new(dir, opts.cache_cap_bytes))),
            downloads_dir: opts.downloads_dir,
        }
    }

    /// The state of `key`, `None` when never asked for (or dropped from memory).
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
            Slot::Failed { .. } => MediaState::Failed,
        })
    }

    pub fn generation(&self) -> u64 {
        self.generation.load(Ordering::SeqCst)
    }

    /// Marks `key` loading; false when it is loading, ready, or failed less than
    /// [`RETRY_AFTER`] ago.
    fn begin(&self, key: &MediaKey) -> bool {
        let mut s = self.slots.lock().unwrap();
        let idle = match s.map.get(key) {
            None => true,
            Some(Slot::Failed { at }) => at.elapsed() >= RETRY_AFTER,
            Some(_) => false,
        };
        if idle {
            s.map.insert(key.clone(), Slot::Loading);
        }
        idle
    }

    /// Stores the outcome, drops the least recently used bytes over [`MEMORY_CAP`] and bumps
    /// the generation.
    fn finish(&self, key: &MediaKey, bytes: Option<Arc<[u8]>>) {
        let mut s = self.slots.lock().unwrap();
        s.tick += 1;
        let slot = match bytes {
            Some(bytes) => {
                s.bytes += bytes.len();
                Slot::Ready {
                    bytes,
                    used: s.tick,
                }
            }
            None => Slot::Failed { at: Instant::now() },
        };
        if let Some(Slot::Ready { bytes, .. }) = s.map.insert(key.clone(), slot) {
            s.bytes -= bytes.len();
        }
        if s.bytes > MEMORY_CAP {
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
                if s.bytes <= MEMORY_CAP {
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

/// Whether a reply is an HTML page: Slack's login page instead of the file.
pub(crate) fn is_html(content_type: Option<&str>) -> bool {
    content_type
        .and_then(|ct| ct.split(';').next())
        .is_some_and(|ct| ct.trim().eq_ignore_ascii_case("text/html"))
}

/// Loads `key` unless it is loading, loaded or failed recently. Once done, bumps the media
/// generation and wakes the UI; the view is not republished.
pub(crate) fn request<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, key: MediaKey) {
    if !ctx.media().begin(&key) {
        return;
    }
    let ctx = ctx.clone();
    tokio::spawn(async move {
        let bytes = load(&ctx, &key).await;
        ctx.media().finish(&key, bytes);
        ctx.wake();
    });
}

/// From disk, else from the source (stored on disk then). `None` when it failed or is not
/// an image.
async fn load<S: SlackSource + 'static>(ctx: &Ctx<S>, key: &MediaKey) -> Option<Arc<[u8]>> {
    let media = ctx.media();
    if let Some(disk) = media.disk.clone() {
        let k = key.0.clone();
        if let Ok(Some(bytes)) = tokio::task::spawn_blocking(move || disk.read(&k)).await {
            return Some(bytes.into());
        }
    }
    let fetched = {
        let _permit = media.fetches.clone().acquire_owned().await.ok()?;
        ctx.source.get_media(&key.0, MEDIA_MAX).await.ok()?
    };
    if fetched.bytes.is_empty() || is_html(fetched.content_type.as_deref()) {
        return None;
    }
    let bytes: Arc<[u8]> = fetched.bytes.into();
    if let Some(disk) = media.disk.clone() {
        let (k, b) = (key.0.clone(), bytes.clone());
        // A cache that cannot be written only costs a refetch later.
        let _ = tokio::task::spawn_blocking(move || disk.write(&k, &b)).await;
    }
    Some(bytes)
}
