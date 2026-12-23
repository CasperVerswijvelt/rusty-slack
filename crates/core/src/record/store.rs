//! Recording files: `<id>.<ext>` and its sidecar `<id>.json` in one folder. Unsent recordings
//! live here across restarts, so a file is removed only when the caller says so, or when it
//! holds nothing.

use super::{RecordKind, RecordTarget};
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

const SIDECAR: &str = "json";
/// The extensions a recording may have, for a delete that cannot read its sidecar.
const MEDIA: [&str; 3] = ["m4a", "mov", "wav"];

/// A new recording id: unique, and later ids sort after earlier ones.
pub fn new_id() -> String {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis());
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    format!("{millis:013}-{}-{n:06}", std::process::id())
}

#[derive(Serialize, Deserialize)]
struct Sidecar {
    team: String,
    composer: String,
    kind: RecordKind,
    /// The media file's name in the same folder.
    file: String,
    duration: f64,
    levels: Vec<u8>,
    finished: bool,
}

/// A recording on disk.
#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub id: String,
    pub target: RecordTarget,
    pub kind: RecordKind,
    pub file_name: String,
    /// The media file.
    pub path: PathBuf,
    /// Seconds; 0 when the recording was never finished.
    pub duration: f64,
    pub levels: Vec<u8>,
    pub finished: bool,
}

/// `name` is one plain `<id>.<ext>` file of the folder, not a sidecar.
fn media_name(id: &str, name: &str) -> bool {
    let mut parts = Path::new(name).components();
    let plain = matches!(
        (parts.next(), parts.next()),
        (Some(Component::Normal(part)), None) if part == name
    );
    plain
        && !id.is_empty()
        && !name.contains(['/', '\\'])
        && name
            .strip_prefix(id)
            .and_then(|rest| rest.strip_prefix('.'))
            .is_some_and(|ext| !ext.is_empty() && ext != SIDECAR)
}

fn remove(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(e) if e.kind() != ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

/// The folder of recordings.
pub struct RecordingStore {
    dir: PathBuf,
}

impl RecordingStore {
    /// Nothing is made on disk until the first [`RecordingStore::create`].
    pub fn new(dir: PathBuf) -> Self {
        RecordingStore { dir }
    }

    fn sidecar_path(&self, id: &str) -> PathBuf {
        self.dir.join(format!("{id}.{SIDECAR}"))
    }

    fn temp_path(&self, id: &str) -> PathBuf {
        self.dir.join(format!("{id}.{SIDECAR}.tmp"))
    }

    /// `id`'s sidecar, when it reads and names a file of this folder.
    fn read(&self, id: &str) -> Option<Sidecar> {
        let data = fs::read(self.sidecar_path(id)).ok()?;
        let sidecar: Sidecar = serde_json::from_slice(&data).ok()?;
        media_name(id, &sidecar.file).then_some(sidecar)
    }

    /// Writes the sidecar through a temp file, so it is whole or as it was.
    fn write(&self, id: &str, sidecar: &Sidecar) -> io::Result<()> {
        let data = serde_json::to_vec(sidecar)?;
        let temp = self.temp_path(id);
        let mut file = fs::File::create(&temp)?;
        io::Write::write_all(&mut file, &data)?;
        file.sync_all()?;
        fs::rename(temp, self.sidecar_path(id))
    }

    fn to_entry(&self, id: &str, s: Sidecar) -> Entry {
        Entry {
            id: id.to_string(),
            target: RecordTarget {
                team: s.team,
                composer: s.composer,
            },
            kind: s.kind,
            path: self.dir.join(&s.file),
            file_name: s.file,
            duration: s.duration,
            levels: s.levels,
            finished: s.finished,
        }
    }

    /// The ids that have a sidecar, oldest first. None without the folder.
    fn ids(&self) -> io::Result<Vec<String>> {
        let entries = match fs::read_dir(&self.dir) {
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
            entries => entries?,
        };
        let mut ids = Vec::new();
        for entry in entries {
            let path = entry?.path();
            if path.extension().is_some_and(|e| e == SIDECAR)
                && let Some(id) = path.file_stem().and_then(|s| s.to_str())
            {
                ids.push(id.to_string());
            }
        }
        ids.sort();
        Ok(ids)
    }

    /// Writes the sidecar of a recording about to start into `file_name`, `<id>.<ext>` with a
    /// [`new_id`] and the extension the device really writes.
    pub fn create(
        &self,
        target: &RecordTarget,
        kind: RecordKind,
        file_name: &str,
    ) -> io::Result<Entry> {
        let id = file_name.rsplit_once('.').map_or("", |(id, _)| id);
        if !media_name(id, file_name) {
            return Err(io::Error::from(ErrorKind::InvalidInput));
        }
        fs::create_dir_all(&self.dir)?;
        let sidecar = Sidecar {
            team: target.team.clone(),
            composer: target.composer.clone(),
            kind,
            file: file_name.to_string(),
            duration: 0.0,
            levels: Vec::new(),
            finished: false,
        };
        self.write(id, &sidecar)?;
        Ok(self.to_entry(id, sidecar))
    }

    /// The recording `id`, when its sidecar reads.
    pub fn entry(&self, id: &str) -> Option<Entry> {
        Some(self.to_entry(id, self.read(id)?))
    }

    /// Records that `id` was stopped, `duration` seconds long.
    pub fn finish(&self, id: &str, duration: f64, levels: &[u8]) -> io::Result<()> {
        let mut sidecar = self
            .read(id)
            .ok_or_else(|| io::Error::from(ErrorKind::NotFound))?;
        // JSON has no NaN: it would break the sidecar.
        sidecar.duration = if duration.is_finite() { duration } else { 0.0 };
        sidecar.levels = levels.to_vec();
        sidecar.finished = true;
        self.write(id, &sidecar)
    }

    /// Removes `id`'s media file, then its sidecar.
    pub fn delete(&self, id: &str) -> io::Result<()> {
        match self.read(id) {
            Some(s) => remove(&self.dir.join(s.file))?,
            None => {
                for ext in MEDIA {
                    let name = format!("{id}.{ext}");
                    if media_name(id, &name) {
                        remove(&self.dir.join(name))?;
                    }
                }
            }
        }
        remove(&self.temp_path(id))?;
        remove(&self.sidecar_path(id))
    }

    /// Removes every recording of `team` (the user signed out), each tried even when another
    /// fails. A broken sidecar names no team and stays.
    pub fn delete_team(&self, team: &str) -> io::Result<()> {
        let mut first = Ok(());
        for id in self.ids()? {
            if self.read(&id).is_some_and(|s| s.team == team) {
                let deleted = self.delete(&id);
                first = first.and(deleted);
            }
        }
        first
    }

    /// The recordings to show again, oldest first. A sidecar whose media file is missing or
    /// empty is a start that never happened and goes; anything unreadable stays untouched.
    /// Call before any new recording: one just created looks like that too.
    pub fn restore(&self) -> Vec<Entry> {
        let mut found = Vec::new();
        for id in self.ids().unwrap_or_default() {
            let Some(sidecar) = self.read(&id) else {
                continue;
            };
            let media = self.dir.join(&sidecar.file);
            match fs::symlink_metadata(&media) {
                Ok(m) if m.is_file() && m.len() > 0 => found.push(self.to_entry(&id, sidecar)),
                Ok(m) if m.is_file() => {
                    let _ = self.delete(&id);
                }
                Err(e) if e.kind() == ErrorKind::NotFound => {
                    let _ = self.delete(&id);
                }
                _ => {}
            }
        }
        found
    }

    /// Free space where the recordings go; `None` where it cannot be read.
    #[cfg(unix)]
    pub fn free_bytes(&self) -> Option<u64> {
        use std::os::unix::ffi::OsStrExt;
        let dir = self.dir.ancestors().find(|d| d.exists())?;
        let path = std::ffi::CString::new(dir.as_os_str().as_bytes()).ok()?;
        let mut stat = std::mem::MaybeUninit::<libc::statvfs>::uninit();
        // SAFETY: `path` is a C string and `stat` is written whole when the call returns 0.
        let stat = unsafe {
            if libc::statvfs(path.as_ptr(), stat.as_mut_ptr()) != 0 {
                return None;
            }
            stat.assume_init()
        };
        // The fields' widths differ between systems.
        #[allow(clippy::unnecessary_cast)]
        Some((stat.f_bavail as u64).saturating_mul(stat.f_frsize as u64))
    }

    /// Free space where the recordings go; `None` where it cannot be read.
    #[cfg(not(unix))]
    pub fn free_bytes(&self) -> Option<u64> {
        None
    }
}

#[cfg(test)]
mod tests;
