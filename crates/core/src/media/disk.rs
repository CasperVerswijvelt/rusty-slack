//! The media disk cache (ruling 3): one file per key named by the hex sha256 of the key, no
//! URL or index on disk. Access time is the file's mtime, touched on read; a write that
//! passes the cap removes the oldest files first. Closed at sign-out: no file is written
//! after that, so the team's folder stays deleted.

use sha2::{Digest, Sha256};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::RwLock;
use std::time::SystemTime;

pub(crate) struct DiskCache {
    dir: PathBuf,
    cap: u64,
    /// Set by [`DiskCache::close`]. Writes hold the read side, so none is running once
    /// `close` returns.
    closed: RwLock<bool>,
}

impl DiskCache {
    pub fn new(dir: PathBuf, cap: u64) -> Self {
        DiskCache {
            dir,
            cap,
            closed: RwLock::new(false),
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

    /// Removes the least recently used files until the total fits the cap; `keep` and part
    /// files (another write in flight) stay.
    fn evict(&self, keep: &Path) {
        let Ok(entries) = fs::read_dir(&self.dir) else {
            return;
        };
        let mut files: Vec<(SystemTime, u64, PathBuf)> = entries
            .flatten()
            .filter(|e| Path::new(&e.file_name()).extension() != Some("part".as_ref()))
            .filter_map(|e| {
                let meta = e.metadata().ok().filter(fs::Metadata::is_file)?;
                Some((meta.modified().ok()?, meta.len(), e.path()))
            })
            .collect();
        let mut total: u64 = files.iter().map(|f| f.1).sum();
        if total <= self.cap {
            return;
        }
        files.sort_by_key(|f| f.0);
        for (_, len, path) in files {
            if total <= self.cap {
                break;
            }
            if path != keep && fs::remove_file(&path).is_ok() {
                total -= len;
            }
        }
    }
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
}
