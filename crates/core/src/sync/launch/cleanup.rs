//! What a sign-out removes from disk, and what a start removes of earlier ones.

use super::{cache_path, team_media_dir};
use slack_auth::SessionStore;
use std::path::{Path, PathBuf};

/// What [`Command::SignOut`] removes from disk once the cache is closed.
pub(in crate::sync) type Forget = Box<dyn FnOnce() + Send>;

/// Deletes `team`'s cache files and media folder, then its saved session (platform store
/// item and `sessions.json` entry). A cache that cannot be deleted leaves a mark for
/// [`delete_left_caches`], other file errors are ignored; a session that could not be deleted
/// comes back at the next launch.
pub(super) fn forget_team(
    data_dir: PathBuf,
    team: String,
    sessions: impl SessionStore + Send + 'static,
) -> Forget {
    Box::new(move || {
        let path = cache_path(&data_dir, &team);
        if let Err(e) = delete_cache(&path) {
            let next = match std::fs::write(mark_path(&path), []) {
                Ok(()) => "trying at the next start",
                Err(_) => "and that could not be noted for the next start",
            };
            eprintln!(
                "slack-core: a signed-out cache was not deleted ({}), {next}",
                e.kind()
            );
        } else {
            keep_cache(&data_dir, &team);
        }
        if let Some(media) = team_media_dir(&data_dir, &team) {
            remove_media_dir(&media);
        }
        let _ = sessions.delete(&team);
    })
}

/// The mark beside the cache at `path` that a sign-out could not delete.
fn mark_path(path: &Path) -> PathBuf {
    path.with_extension(format!("sqlite.{LEFT}"))
}

/// Drops `team`'s mark: it is signed in, so no later start deletes its cache.
pub(super) fn keep_cache(data_dir: &Path, team: &str) {
    let _ = std::fs::remove_file(mark_path(&cache_path(data_dir, team)));
}

/// Deletes the cache at `path` and SQLite's files beside it. A missing file is no error.
fn delete_cache(path: &Path) -> std::io::Result<()> {
    let mut result = Ok(());
    for suffix in ["", "-wal", "-shm", "-journal"] {
        let mut p = path.as_os_str().to_owned();
        p.push(suffix);
        match std::fs::remove_file(p) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => result = Err(e),
            _ => {}
        }
    }
    result
}

/// The list of signed-in teams in the data dir, the session store's.
const INDEX: &str = "sessions.json";

/// The extension of the mark beside a cache that a sign-out could not delete.
const LEFT: &str = "forget";

/// Deletes the caches that sign-outs could not, before anything opens one. The cache of a team
/// in `signed_in` again stays, and loses its mark. A failed delete keeps the mark. Without
/// `sessions.json` who is signed in is unknown: nothing is deleted.
pub(super) fn delete_left_caches(data_dir: &Path, signed_in: &[String]) {
    if data_dir.as_os_str().is_empty() || !data_dir.join(INDEX).is_file() {
        return;
    }
    let Ok(entries) = std::fs::read_dir(data_dir) else {
        return;
    };
    for mark in entries.flatten().map(|e| e.path()) {
        if mark.extension() != Some(LEFT.as_ref()) {
            continue;
        }
        let cache = mark.with_extension("");
        let kept = signed_in.iter().any(|t| cache == cache_path(data_dir, t));
        if kept || delete_cache(&cache).is_ok() {
            let _ = std::fs::remove_file(mark);
        }
    }
}

/// Deletes a team's media folder. Renamed first: a clip download cancelled by the sign-out may
/// still be creating its file, which then fails instead of keeping the folder.
fn remove_media_dir(dir: &Path) {
    let gone = dir.with_extension(GONE);
    let _ = std::fs::remove_dir_all(&gone);
    let renamed = std::fs::rename(dir, &gone).is_ok();
    let _ = std::fs::remove_dir_all(if renamed { &gone } else { dir });
}

/// The extension of a media folder being deleted. Team folders have none.
const GONE: &str = "gone";

/// Deletes the files directly in `<data_dir>/media` (every team's media, kept there by earlier
/// builds) and what is left of a signed-out team's folder; the team folders stay. Errors are
/// ignored: the cache is disposable.
pub(super) fn remove_flat_media(data_dir: &Path) {
    if data_dir.as_os_str().is_empty() {
        return;
    }
    let Ok(entries) = std::fs::read_dir(data_dir.join("media")) else {
        return;
    };
    for e in entries.flatten() {
        if e.file_type().is_ok_and(|t| t.is_file()) {
            let _ = std::fs::remove_file(e.path());
        } else if e.path().extension() == Some(GONE.as_ref()) {
            let _ = std::fs::remove_dir_all(e.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Core;
    use slack_auth::StoredSession;

    /// A delete that fails is tried again at the next start, unless the team is signed in
    /// again. A folder where the file belongs cannot be removed on any platform.
    #[test]
    fn a_cache_that_cannot_be_deleted_goes_at_the_next_start() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().to_path_buf();
        std::fs::write(dir.join(INDEX), "[]").unwrap();
        let cache = cache_path(&dir, "T1");
        std::fs::create_dir(&cache).unwrap();
        forget_team(dir.clone(), "T1".into(), NoSessions)();
        // Still in the way: the mark stays.
        delete_left_caches(&dir, &[]);
        std::fs::remove_dir(&cache).unwrap();

        std::fs::write(&cache, "messages").unwrap();
        delete_left_caches(&dir, &[]);
        assert!(!cache.exists());

        // The mark is gone with it.
        std::fs::write(&cache, "messages").unwrap();
        delete_left_caches(&dir, &[]);
        assert!(cache.exists());

        // A start does it before anything else.
        std::fs::write(dir.join("cache-T1.sqlite.forget"), "").unwrap();
        let tz = chrono_tz::UTC;
        let cores = Core::launch_all(dir, NoSessions, tz, None, Default::default(), || {});
        assert!(cores.is_empty() && !cache.exists());
    }

    #[test]
    fn a_team_signed_in_again_keeps_its_cache() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().to_path_buf();
        std::fs::write(dir.join(INDEX), "[]").unwrap();
        let cache = cache_path(&dir, "T1");
        std::fs::create_dir(&cache).unwrap();
        forget_team(dir.clone(), "T1".into(), NoSessions)();
        std::fs::remove_dir(&cache).unwrap();
        std::fs::write(&cache, "messages").unwrap();
        delete_left_caches(&dir, &["T1".into()]);
        delete_left_caches(&dir, &[]);
        assert!(cache.exists());
    }

    #[test]
    fn without_the_index_nothing_is_deleted() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().to_path_buf();
        let cache = cache_path(&dir, "T1");
        std::fs::write(&cache, "messages").unwrap();
        std::fs::write(mark_path(&cache), "").unwrap();
        delete_left_caches(&dir, &[]);
        assert!(cache.exists() && mark_path(&cache).exists());
    }

    #[test]
    fn a_team_that_starts_loses_its_mark_at_once() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().to_path_buf();
        let mark = mark_path(&cache_path(&dir, "T1"));
        std::fs::write(&mark, "").unwrap();
        let (tz, prefs) = (chrono_tz::UTC, Default::default());
        let team = "T1".into();
        let _core = Core::launch_team(dir, team, NoSessions, tz, None, prefs, || {});
        assert!(!mark.exists());
    }

    #[derive(Clone)]
    struct NoSessions;

    impl SessionStore for NoSessions {
        fn save(&self, _: &StoredSession) -> slack_auth::Result<()> {
            Ok(())
        }
        fn load_all(&self) -> slack_auth::Result<Vec<StoredSession>> {
            Ok(Vec::new())
        }
        fn delete(&self, _: &str) -> slack_auth::Result<()> {
            Ok(())
        }
        fn team_ids(&self) -> slack_auth::Result<Vec<String>> {
            Ok(Vec::new())
        }
    }
}
