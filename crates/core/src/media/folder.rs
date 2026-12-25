//! Where downloads are saved: the folder chosen in Preferences, else the system's Downloads
//! folder. One [`DownloadFolder`] is shared by every workspace's core, so a change applies to
//! the next download everywhere. Nothing here creates a folder, and nothing but
//! [`DownloadFolder::resolve`] and [`DownloadFolder::check`] touches the disk (macOS asks for
//! folder access on the first touch).

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

const NAME_REFUSED: &str = "That folder's name has characters Rusty Slack can't use.";

/// The download folder, cheap to clone. The default is fixed; the chosen folder is shared.
#[derive(Debug, Clone, Default)]
pub struct DownloadFolder {
    default: Option<Arc<Path>>,
    shared: Arc<Mutex<Shared>>,
}

#[derive(Debug, Default)]
struct Shared {
    chosen: Option<PathBuf>,
    /// Checks started, and the number of the one `checked` holds: an older answer that comes
    /// late is dropped.
    started: u64,
    answered: u64,
    /// The folder last checked and whether a file could be created in it.
    checked: Option<(PathBuf, bool)>,
}

/// Where one download goes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Resolved {
    pub dir: Option<PathBuf>,
    /// The chosen folder could not be used, so `dir` is the default.
    pub fell_back: bool,
    /// The chosen folder at that moment.
    pub chosen: Option<PathBuf>,
}

impl Resolved {
    /// What the toast says when the download fell back.
    pub(crate) fn notice(&self) -> Option<String> {
        let (chosen, dir) = (self.chosen.as_deref()?, self.dir.as_deref()?);
        let home = std::env::home_dir();
        self.fell_back.then(|| {
            format!(
                "Couldn't use {}. Saved to {}.",
                shown(chosen, home.as_deref()),
                shown(dir, home.as_deref())
            )
        })
    }
}

/// The "Downloads" row of Preferences.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FolderRow {
    /// The folder, the home folder shortened to `~`.
    pub path: String,
    /// Another folder than the default is chosen.
    pub can_reset: bool,
    pub note: Option<String>,
}

impl DownloadFolder {
    pub fn new(default: Option<PathBuf>) -> Self {
        DownloadFolder {
            default: default.map(Into::into),
            shared: Arc::default(),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Shared> {
        self.shared.lock().unwrap()
    }

    pub fn set_chosen(&self, chosen: Option<PathBuf>) {
        self.lock().chosen = chosen;
    }

    pub fn chosen(&self) -> Option<PathBuf> {
        self.lock().chosen.clone()
    }

    /// Either folder is set: a download can be tried.
    pub fn available(&self) -> bool {
        self.default.is_some() || self.lock().chosen.is_some()
    }

    /// The chosen folder if a file can be created in it, else the default. Blocks on the disk.
    pub fn resolve(&self) -> Resolved {
        let chosen = self.chosen();
        let default = || self.default.as_deref().map(Path::to_path_buf);
        let (dir, fell_back) = match &chosen {
            Some(c) if usable(c) => (Some(c.clone()), false),
            Some(_) => (default(), self.default.is_some()),
            None => (default(), false),
        };
        Resolved {
            dir,
            fell_back,
            chosen,
        }
    }

    /// Checks the chosen folder on a thread of its own, then calls `done`. [`Self::row`] shows
    /// the answer. Nothing to do with no chosen folder.
    pub fn check(&self, done: impl FnOnce() + Send + 'static) {
        let (dir, n) = {
            let mut s = self.lock();
            let Some(dir) = s.chosen.clone() else {
                return;
            };
            s.started += 1;
            (dir, s.started)
        };
        let folder = self.clone();
        std::thread::spawn(move || {
            let ok = usable(&dir);
            folder.answer(n, dir, ok);
            done();
        });
    }

    fn answer(&self, n: u64, dir: PathBuf, ok: bool) {
        let mut s = self.lock();
        if n > s.answered {
            s.answered = n;
            s.checked = Some((dir, ok));
        }
    }

    /// What Preferences shows. `refused`: the folder just picked was not taken.
    pub fn row(&self, refused: bool) -> FolderRow {
        let home = std::env::home_dir();
        let home = home.as_deref();
        let s = self.lock();
        let default = self.default.as_deref();
        let chosen = s.chosen.as_deref();
        let bad = s
            .checked
            .as_ref()
            .is_some_and(|(dir, ok)| !ok && chosen == Some(dir.as_path()));
        let note = if refused {
            Some(NAME_REFUSED.to_string())
        } else if bad {
            Some(match default {
                Some(d) => format!(
                    "Rusty Slack can't save here. Files are saved in {} instead.",
                    shown(d, home)
                ),
                None => "Rusty Slack can't save here.".to_string(),
            })
        } else {
            None
        };
        FolderRow {
            path: chosen
                .or(default)
                .map_or_else(|| "No folder".to_string(), |p| shown(p, home)),
            can_reset: chosen.is_some() && chosen != default,
            note,
        }
    }
}

/// Whether `dir` can be chosen: its name is kept in the settings and the cache as text.
pub fn folder_name_ok(dir: &Path) -> bool {
    dir.to_str().is_some()
}

/// An absolute folder a file can be created in: one is, and removed again.
fn usable(dir: &Path) -> bool {
    static SEQ: AtomicU64 = AtomicU64::new(0);
    if !dir.is_absolute() || !folder_name_ok(dir) {
        return false;
    }
    let seq = SEQ.fetch_add(1, Ordering::Relaxed);
    let probe = dir.join(format!(".rusty-slack-{}-{seq}.probe", std::process::id()));
    let made = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&probe);
    let ok = made.is_ok();
    drop(made);
    if ok {
        let _ = fs::remove_file(&probe);
    }
    ok
}

/// `path` as shown: the home folder written `~`.
fn shown(path: &Path, home: Option<&Path>) -> String {
    match home.and_then(|h| path.strip_prefix(h).ok()) {
        Some(rest) if rest.as_os_str().is_empty() => "~".to_string(),
        Some(rest) => format!("~{}{}", std::path::MAIN_SEPARATOR, rest.display()),
        None => path.display().to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_home_folder_is_shortened() {
        let home = Path::new("/home/me");
        let sep = std::path::MAIN_SEPARATOR;
        let at = |p: &str| shown(Path::new(p), Some(home));
        assert_eq!(at("/home/me"), "~");
        assert_eq!(at("/home/me/Downloads"), format!("~{sep}Downloads"));
        assert_eq!(at("/home/meg/x"), "/home/meg/x");
        assert_eq!(shown(Path::new("/x"), None), "/x");
    }

    #[test]
    fn the_row_offers_the_default_only_for_another_folder() {
        let folder = DownloadFolder::new(Some("/d/Downloads".into()));
        let row = folder.row(false);
        assert_eq!((row.path.as_str(), row.can_reset), ("/d/Downloads", false));
        folder.set_chosen(Some("/d/Downloads".into()));
        assert!(!folder.row(false).can_reset);
        folder.set_chosen(Some("/d/Work".into()));
        let row = folder.row(false);
        assert_eq!((row.path.as_str(), row.can_reset), ("/d/Work", true));
        assert_eq!(row.note, None, "not checked yet");
        assert_eq!(folder.row(true).note.as_deref(), Some(NAME_REFUSED));
        assert_eq!(DownloadFolder::default().row(false).path, "No folder");
    }

    #[test]
    fn a_late_answer_does_not_replace_a_newer_one() {
        let folder = DownloadFolder::new(Some("/d/Downloads".into()));
        folder.set_chosen(Some("/d/Work".into()));
        folder.answer(2, "/d/Work".into(), true);
        folder.answer(1, "/d/Work".into(), false);
        assert_eq!(folder.row(false).note, None);
        folder.answer(3, "/d/Work".into(), false);
        let note = folder.row(false).note.unwrap();
        assert!(note.ends_with("saved in /d/Downloads instead."), "{note}");
        // The answer is about another folder than the chosen one.
        folder.set_chosen(Some("/d/Other".into()));
        assert_eq!(folder.row(false).note, None);
    }

    #[cfg(unix)]
    #[test]
    fn a_name_that_is_not_utf8_is_refused() {
        use std::os::unix::ffi::OsStrExt;
        let dir = Path::new(std::ffi::OsStr::from_bytes(b"/d/\xff"));
        assert!(!folder_name_ok(dir));
        assert!(!usable(dir));
    }
}
