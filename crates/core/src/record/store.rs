//! Recording files: `<id>.<ext>` and its sidecar `<id>.json` in one folder. Unsent recordings
//! live here across restarts, so a file is removed only when the caller says so, or when it
//! holds nothing.

use super::{RecordKind, RecordTarget};
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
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

/// `id` has the form of a [`new_id`].
fn is_new_id(id: &str) -> bool {
    let parts: Vec<&str> = id.split('-').collect();
    let digits = |p: &&str| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit());
    matches!(parts[..], [millis, _, n] if millis.len() == 13 && n.len() >= 6)
        && parts.iter().all(digits)
}

/// When the recording of a [`new_id`] was started.
pub(crate) fn recorded_at(id: &str) -> Option<chrono::DateTime<chrono::Utc>> {
    let millis = id.split('-').next().filter(|m| m.len() == 13)?;
    chrono::DateTime::from_timestamp_millis(millis.parse().ok()?)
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
    /// A send of it may have reached Slack.
    #[serde(default)]
    send_started: bool,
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
    /// A send of it may have reached Slack.
    pub send_started: bool,
}

/// What [`RecordingStore::restore`] found.
#[derive(Debug, Default, PartialEq)]
pub struct Restored {
    /// Oldest first.
    pub entries: Vec<Entry>,
    /// The folder or a recording in it could not be read. What is there stays.
    pub unread: bool,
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

/// The file holds something; `None` when that cannot be told.
fn has_data(path: &Path) -> Option<bool> {
    match fs::symlink_metadata(path) {
        Ok(m) if m.is_file() => Some(m.len() > 0),
        Err(e) if matches!(e.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => Some(false),
        _ => None,
    }
}

/// The folder of recordings.
pub struct RecordingStore {
    dir: PathBuf,
    /// The recording this store is making, by its lock. The system drops the lock with the
    /// process, so another copy of the app can tell a recording that runs from one a crash left.
    making: RefCell<Option<(String, fs::File)>>,
}

impl RecordingStore {
    /// Nothing is made on disk until the first [`RecordingStore::create`].
    pub fn new(dir: PathBuf) -> Self {
        RecordingStore {
            dir,
            making: RefCell::default(),
        }
    }

    fn sidecar_path(&self, id: &str) -> PathBuf {
        self.dir.join(format!("{id}.{SIDECAR}"))
    }

    fn temp_path(&self, id: &str) -> PathBuf {
        self.dir.join(format!("{id}.{SIDECAR}.tmp"))
    }

    fn lock_path(&self, id: &str) -> PathBuf {
        self.dir.join(format!("{id}.lock"))
    }

    fn lock(&self, id: &str) -> io::Result<()> {
        let file = fs::File::create(self.lock_path(id))?;
        // Where a folder has no locks the recording still goes on.
        let _ = file.try_lock();
        *self.making.borrow_mut() = Some((id.to_string(), file));
        Ok(())
    }

    fn unlock(&self, id: &str) {
        // Closed first: Windows removes no open file.
        drop(self.making.borrow_mut().take_if(|(of, _)| of == id));
        let _ = remove(&self.lock_path(id));
    }

    /// `id` is being recorded right now, here or by another running copy of the app; `None`
    /// when that cannot be told.
    fn being_made(&self, id: &str) -> Option<bool> {
        match fs::File::open(self.lock_path(id)) {
            Err(e) => (e.kind() == ErrorKind::NotFound).then_some(false),
            Ok(file) => match file.try_lock_shared() {
                Ok(()) => Some(false),
                Err(fs::TryLockError::WouldBlock) => Some(true),
                Err(fs::TryLockError::Error(_)) => None,
            },
        }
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
            send_started: s.send_started,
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
            send_started: false,
        };
        // Before the sidecar, which is what another copy finds.
        self.lock(id)?;
        self.write(id, &sidecar).inspect_err(|_| self.unlock(id))?;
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
        let written = self.write(id, &sidecar);
        self.unlock(id);
        written
    }

    /// Records whether a send of `id` may have reached Slack. Writes only on a change. Only
    /// the core's sends call this, after [`RecordingStore::finish`] had its turn.
    pub fn set_send_started(&self, id: &str, started: bool) -> io::Result<()> {
        let mut sidecar = self
            .read(id)
            .ok_or_else(|| io::Error::from(ErrorKind::NotFound))?;
        if sidecar.send_started == started {
            return Ok(());
        }
        sidecar.send_started = started;
        self.write(id, &sidecar)
    }

    /// Removes `id`'s media file, then its sidecar.
    pub fn delete(&self, id: &str) -> io::Result<()> {
        self.unlock(id);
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
    /// fails. A broken sidecar names no team and stays, and so does what another copy of the
    /// app records right now.
    pub fn delete_team(&self, team: &str) -> io::Result<()> {
        let mut first = Ok(());
        for id in self.ids()? {
            if self.read(&id).is_some_and(|s| s.team == team) && self.being_made(&id) != Some(true)
            {
                let deleted = self.delete(&id);
                first = first.and(deleted);
            }
        }
        first
    }

    /// `team` has recordings here, or that cannot be told.
    pub fn has_team(&self, team: &str) -> bool {
        let of_team = |id: &String| self.read(id).is_some_and(|s| s.team == team);
        self.ids().map_or(true, |ids| ids.iter().any(of_team))
    }

    /// Something of recording `id` is still here: a media file that is not empty, or one that
    /// cannot be looked at.
    pub fn holds(&self, id: &str) -> bool {
        MEDIA.iter().any(|ext| {
            let name = format!("{id}.{ext}");
            media_name(id, &name) && has_data(&self.dir.join(name)) != Some(false)
        })
    }

    /// Removes media files of ours without a sidecar: a cancelled recording whose device closed
    /// its file after the delete, when the app was gone. What cannot be told stays.
    fn remove_orphans(&self) {
        let missing = |path: &Path| {
            fs::symlink_metadata(path).is_err_and(|e| e.kind() == ErrorKind::NotFound)
        };
        for file in fs::read_dir(&self.dir).into_iter().flatten().flatten() {
            let path = file.path();
            let ext = path.extension().and_then(|e| e.to_str());
            let id = path.file_stem().and_then(|s| s.to_str());
            if let (Some(id), Some(ext)) = (id, ext)
                && MEDIA.contains(&ext)
                && is_new_id(id)
                && file.file_type().is_ok_and(|t| t.is_file())
                && missing(&self.sidecar_path(id))
                && self.being_made(id) == Some(false)
            {
                let _ = remove(&path);
            }
        }
    }

    /// The recordings to show again. A sidecar whose media file is missing or empty is a start
    /// that never happened and goes; anything unreadable stays untouched, and so does what is
    /// being recorded right now.
    pub fn restore(&self) -> Restored {
        let mut found = Restored::default();
        let Ok(ids) = self.ids() else {
            found.unread = true;
            return found;
        };
        self.remove_orphans();
        for id in ids {
            let Some(sidecar) = self.read(&id) else {
                found.unread |= self.holds(&id);
                continue;
            };
            let making = match sidecar.finished {
                true => Some(false),
                false => self.being_made(&id),
            };
            if making == Some(true) {
                continue;
            }
            match has_data(&self.dir.join(&sidecar.file)) {
                Some(true) => found.entries.push(self.to_entry(&id, sidecar)),
                Some(false) if making.is_some() => {
                    let _ = self.delete(&id);
                }
                // It may have just started.
                Some(false) => {}
                None => found.unread = true,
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
