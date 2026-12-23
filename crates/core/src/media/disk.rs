//! The media disk cache (ruling 3): one file per key named by the hex sha256 of the key, no
//! URL or index on disk. Access time is the file's mtime, touched on read; a write that
//! passes the cap removes the oldest files first. Clips are kept here too, named
//! `<sha256>.<extension>`: a trim takes them before the pictures, except the pinned one. Closed
//! at sign-out: no file is written after that, so the team's folder stays deleted.

use sha2::{Digest, Sha256};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, RwLock};
use std::time::{Duration, SystemTime};

pub(crate) struct DiskCache {
    dir: PathBuf,
    cap: u64,
    /// Set by [`DiskCache::close`]. Writes hold the read side, so none is running once
    /// `close` returns.
    closed: RwLock<bool>,
    /// Held while a file is deleted or a clip is pinned, so a trim never deletes a clip that is
    /// just being pinned. Taken after `closed`.
    clip: Mutex<Clip>,
    opened: SystemTime,
}

/// The one clip in use.
#[derive(Default)]
struct Clip {
    /// The newest load or cancel. An older one keeps and pins nothing any more.
    seq: u64,
    /// No trim removes this file.
    pinned: Option<PathBuf>,
    /// The last part handed out.
    part: Option<PathBuf>,
}

impl DiskCache {
    pub fn new(dir: PathBuf, cap: u64) -> Self {
        DiskCache {
            dir,
            cap,
            closed: RwLock::new(false),
            clip: Mutex::default(),
            opened: SystemTime::now(),
        }
    }

    pub fn cap(&self) -> u64 {
        self.cap
    }

    /// Load or cancel `seq` starts: the pinned clip may go, and earlier loads keep nothing.
    pub fn start_clip(&self, seq: u64) {
        let mut clip = self.clip.lock().unwrap();
        clip.seq = seq;
        clip.pinned = None;
    }

    /// Pins clip file `name` for load `seq` and marks it used now; `None` when it is not on
    /// disk.
    pub fn cached_clip(&self, seq: u64, name: &str) -> Option<PathBuf> {
        let closed = self.closed.read().unwrap();
        let mut clip = self.clip.lock().unwrap();
        let path = self.dir.join(name);
        let there = fs::symlink_metadata(&path).is_ok_and(|m| m.is_file());
        if *closed || clip.seq != seq || !there {
            return None;
        }
        clip.pinned = Some(path.clone());
        touch(&path);
        Some(path)
    }

    /// A new part file name for load `seq` of clip `name`, in the folder made for it.
    pub fn clip_part(&self, seq: u64, name: &str) -> Option<PathBuf> {
        static PARTS: AtomicU64 = AtomicU64::new(0);
        let closed = self.closed.read().unwrap();
        let mut clip = self.clip.lock().unwrap();
        if *closed || clip.seq != seq {
            return None;
        }
        // A load cancelled while its file was being created may have left it.
        if let Some(old) = clip.part.take() {
            let _ = fs::remove_file(old);
        }
        fs::create_dir_all(&self.dir).ok()?;
        let n = PARTS.fetch_add(1, Ordering::Relaxed);
        let part = self
            .dir
            .join(format!("{name}.{}-{n}.part", std::process::id()));
        clip.part = Some(part.clone());
        Some(part)
    }

    /// Gives the downloaded `part` of load `seq` its name, pins it and trims the cache. `None`
    /// when it is empty, after [`DiskCache::close`], or once another load or a cancel came.
    pub fn keep_clip(&self, seq: u64, part: &Path, name: &str) -> Option<PathBuf> {
        let closed = self.closed.read().unwrap();
        let path = self.dir.join(name);
        {
            let mut clip = self.clip.lock().unwrap();
            if *closed || clip.seq != seq || fs::metadata(part).ok()?.len() == 0 {
                return None;
            }
            fs::rename(part, &path).ok()?;
            clip.pinned = Some(path.clone());
        }
        self.evict(&path);
        Some(path)
    }

    /// Deletes the part files older than this cache; a second's margin for coarse file times.
    pub fn remove_old_parts(&self) {
        let Ok(entries) = fs::read_dir(&self.dir) else {
            return;
        };
        let before = self.opened - Duration::from_secs(1);
        for e in entries.flatten().filter(|e| is_part(&e.path())) {
            let old = e.metadata().and_then(|m| m.modified());
            if old.is_ok_and(|t| t < before) {
                let _ = fs::remove_file(e.path());
            }
        }
    }

    /// Drops every later read and write; waits for a write in flight to end first.
    pub fn close(&self) {
        *self.closed.write().unwrap() = true;
    }

    fn path(&self, key: &str) -> PathBuf {
        self.dir.join(hex::encode(Sha256::digest(key.as_bytes())))
    }

    /// The cached bytes of `key`, marking them used now.
    pub fn read(&self, key: &str) -> Option<Vec<u8>> {
        if *self.closed.read().unwrap() {
            return None;
        }
        let path = self.path(key);
        let bytes = fs::read(&path).ok()?;
        touch(&path);
        Some(bytes)
    }

    /// Forgets `key`: its bytes are no image, so a retry must fetch them again.
    pub fn remove(&self, key: &str) {
        if !*self.closed.read().unwrap() {
            let _ = fs::remove_file(self.path(key));
        }
    }

    /// Stores `bytes` for `key` (written whole, then renamed into place), then trims the
    /// cache to its cap. Something larger than the cap, or written after
    /// [`DiskCache::close`], is not stored.
    pub fn write(&self, key: &str, bytes: &[u8]) -> io::Result<()> {
        let closed = self.closed.read().unwrap();
        if *closed || bytes.len() as u64 > self.cap {
            return Ok(());
        }
        fs::create_dir_all(&self.dir)?;
        let path = self.path(key);
        let part = path.with_extension("part");
        if let Err(e) = fs::write(&part, bytes).and_then(|()| fs::rename(&part, &path)) {
            let _ = fs::remove_file(&part);
            return Err(e);
        }
        self.evict(&path);
        Ok(())
    }

    /// Removes files until the total fits the cap: clips first, then pictures, the least
    /// recently used first. `keep`, the pinned clip and part files (another write in flight)
    /// stay.
    fn evict(&self, keep: &Path) {
        let Ok(entries) = fs::read_dir(&self.dir) else {
            return;
        };
        let mut files: Vec<(SystemTime, u64, PathBuf)> = entries
            .flatten()
            .filter(|e| !is_part(&e.path()))
            .filter_map(|e| {
                let meta = e.metadata().ok().filter(fs::Metadata::is_file)?;
                Some((meta.modified().ok()?, meta.len(), e.path()))
            })
            .collect();
        let mut total: u64 = files.iter().map(|f| f.1).sum();
        if total <= self.cap {
            return;
        }
        // Only clips have an extension.
        files.sort_by_key(|f| (f.2.extension().is_none(), f.0));
        for (_, len, path) in files {
            if total <= self.cap {
                break;
            }
            let clip = self.clip.lock().unwrap();
            if path != keep && clip.pinned.as_ref() != Some(&path) && fs::remove_file(&path).is_ok()
            {
                total -= len;
            }
        }
    }
}

fn is_part(path: &Path) -> bool {
    path.extension() == Some("part".as_ref())
}

fn touch(path: &Path) {
    if let Ok(f) = fs::OpenOptions::new().write(true).open(path) {
        let _ = f.set_modified(SystemTime::now());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn temp(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("slack-core-disk-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    fn set_mtime(path: &Path, secs_ago: u64) {
        let f = fs::OpenOptions::new().write(true).open(path).unwrap();
        f.set_modified(SystemTime::now() - Duration::from_secs(secs_ago))
            .unwrap();
    }

    #[test]
    fn cache_evicts_oldest_over_cap() {
        let dir = temp("evict");
        let cache = DiskCache::new(dir.clone(), 250);
        cache.write("a", &[1; 100]).unwrap();
        cache.write("b", &[2; 100]).unwrap();
        set_mtime(&cache.path("a"), 200);
        set_mtime(&cache.path("b"), 100);
        // Reading `a` makes `b` the oldest.
        assert_eq!(cache.read("a").unwrap(), [1; 100]);
        cache.write("c", &[3; 100]).unwrap();
        assert!(cache.read("b").is_none());
        assert!(cache.read("a").is_some());
        assert!(cache.read("c").is_some());
        // Larger than the cap: not stored, nothing evicted.
        cache.write("d", &[4; 300]).unwrap();
        assert!(cache.read("d").is_none());
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 2);
        let _ = fs::remove_dir_all(&dir);
    }

    fn keep(cache: &DiskCache, seq: u64, name: &str, len: usize) -> Option<PathBuf> {
        cache.start_clip(seq);
        let part = cache.clip_part(seq, name)?;
        fs::write(&part, vec![0; len]).unwrap();
        cache.keep_clip(seq, &part, name)
    }

    #[test]
    fn a_trim_spares_the_pinned_clip() {
        let dir = temp("pin");
        let cache = DiskCache::new(dir.clone(), 250);
        let old = keep(&cache, 1, "old.mp4", 60).unwrap();
        let older = keep(&cache, 2, "older.mp3", 60).unwrap();
        cache.write("a", &[1; 60]).unwrap();
        let pinned = keep(&cache, 3, "now.mp4", 60).unwrap();
        for (path, ago) in [
            (&pinned, 400),
            (&cache.path("a"), 300),
            (&older, 200),
            (&old, 100),
        ] {
            set_mtime(path, ago);
        }
        // Clips go first, oldest first, though the picture and the pinned clip are older.
        cache.write("b", &[2; 60]).unwrap();
        assert!(!older.exists());
        assert!(old.exists() && pinned.exists() && cache.path("a").exists());
        // Then pictures.
        set_mtime(&cache.path("b"), 50);
        cache.write("c", &[3; 130]).unwrap();
        assert!(!old.exists() && !cache.path("a").exists());
        assert!(pinned.exists() && cache.path("b").exists());
        // Unpinned, it is a clip like the others.
        cache.start_clip(4);
        cache.write("d", &[4; 60]).unwrap();
        assert!(!pinned.exists());
        let _ = fs::remove_dir_all(&dir);
    }

    /// Pictures written while clips load: whatever is ready stays on disk.
    #[test]
    fn concurrent_picture_writes_never_take_the_ready_clip() {
        let dir = temp("race");
        let cache = DiskCache::new(dir.clone(), 250);
        std::thread::scope(|s| {
            let cache = &cache;
            for t in 0..3 {
                s.spawn(move || {
                    for i in 0..150 {
                        cache.write(&format!("{t}-{i}"), &[0; 90]).unwrap();
                    }
                });
            }
            s.spawn(move || {
                for seq in 1..150 {
                    let name = format!("{}.mp4", seq % 3);
                    cache.start_clip(seq);
                    let path = cache
                        .cached_clip(seq, &name)
                        .or_else(|| keep(cache, seq, &name, 90))
                        .unwrap();
                    for _ in 0..20 {
                        assert!(path.exists(), "clip {seq}");
                    }
                }
            });
        });
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_superseded_or_closed_load_keeps_nothing() {
        let dir = temp("superseded");
        let cache = DiskCache::new(dir.clone(), 250);
        cache.start_clip(1);
        let first = cache.clip_part(1, "a.mp4").unwrap();
        fs::write(&first, b"clip").unwrap();
        // The same clip again: another part, the abandoned one goes.
        cache.start_clip(2);
        let second = cache.clip_part(2, "a.mp4").unwrap();
        assert_ne!(first, second);
        assert!(!first.exists());
        fs::write(&first, b"clip").unwrap();
        assert_eq!(cache.keep_clip(1, &first, "a.mp4"), None);
        assert_eq!(cache.cached_clip(2, "a.mp4"), None);
        // An empty answer is no clip.
        fs::write(&second, b"").unwrap();
        assert_eq!(cache.keep_clip(2, &second, "a.mp4"), None);
        fs::write(&second, b"clip").unwrap();
        cache.close();
        assert_eq!(cache.keep_clip(2, &second, "a.mp4"), None);
        assert!(!dir.join("a.mp4").exists());
        fs::remove_dir_all(&dir).unwrap();
        assert_eq!(cache.clip_part(2, "a.mp4"), None);
        assert!(!dir.exists(), "never made again");
    }

    #[test]
    fn old_parts_go_when_the_cache_opens() {
        let dir = temp("parts");
        fs::create_dir_all(&dir).unwrap();
        for name in ["old.mp4.1-0.part", "0a1b.part", "clip.mp4"] {
            fs::write(dir.join(name), b"x").unwrap();
            set_mtime(&dir.join(name), 100);
        }
        let cache = DiskCache::new(dir.clone(), 250);
        cache.start_clip(1);
        let new = cache.clip_part(1, "new.mp4").unwrap();
        fs::write(&new, b"x").unwrap();
        cache.remove_old_parts();
        assert!(new.exists() && dir.join("clip.mp4").exists());
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 2);
        let _ = fs::remove_dir_all(&dir);
    }
}
