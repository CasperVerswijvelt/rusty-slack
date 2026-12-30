//! Saving a message's file to the downloads folder (ruling 6).

use super::{DownloadFolder, OpenAction};
use crate::idle::{counted_blocking, spawn_blocking_counted};
use crate::model::Model;
use crate::source::SlackSource;
use crate::sync::Ctx;
use slack_api::is_html;
use slack_store::FileRecord;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

/// Largest file saved (Slack's upload limit).
const DOWNLOAD_MAX: usize = 1024 * 1024 * 1024;
/// Longest saved name, in bytes.
const NAME_MAX: usize = 200;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DownloadState {
    Running,
    Done,
    Failed,
}

/// Downloads file `file_id` of message `ts` in `channel`, loaded or cached. A file on no such
/// message, or no downloads folder, fails at once.
pub(crate) fn start<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    channel: String,
    ts: String,
    file_id: String,
) {
    let file = find_file(ctx, &channel, &ts, &file_id);
    start_file(ctx, file_id, file);
}

/// File `file_id` of message `ts` in `channel`, loaded or cached.
pub(crate) fn find_file<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    channel: &str,
    ts: &str,
    file_id: &str,
) -> Option<FileRecord> {
    let files = message_files(ctx, channel, ts)?;
    files.into_iter().find(|f| f.id == file_id)
}

/// The files of message `ts` in `channel`, loaded or cached.
fn message_files<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    channel: &str,
    ts: &str,
) -> Option<Vec<FileRecord>> {
    let loaded = ctx
        .model
        .lock()
        .unwrap()
        .find(channel, ts)
        .map(|r| r.files.clone());
    loaded.or_else(|| {
        let stored = ctx.store.lock().unwrap().message(channel, ts);
        stored.ok().flatten().map(|r| r.files)
    })
}

/// Downloads `file` (file `file_id`); `None`, or no downloads folder, fails at once.
pub(crate) fn start_file<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    file_id: String,
    file: Option<FileRecord>,
) {
    let Some((file, url)) = claim_download(ctx, &file_id, file) else {
        return;
    };
    let ctx = ctx.clone();
    tokio::spawn(async move {
        if let Ok(Some(said)) = run(&ctx, file_id, file, url).await {
            ctx.toast(said, None);
        }
    });
}

/// Marks download `file_id` as running and publishes; what [`run`] then fetches. `None` when it
/// runs already, or, marked failed, when there is nothing to fetch or no folder to put it in.
fn claim_download<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    file_id: &str,
    file: Option<FileRecord>,
) -> Option<(FileRecord, String)> {
    let available = ctx.media().downloads.available();
    let job = {
        let mut m = ctx.model.lock().unwrap();
        if m.downloads.get(file_id) == Some(&DownloadState::Running) {
            return None;
        }
        let job = file.filter(|_| available).and_then(|f| {
            let url = f.url_private_download.clone().or(f.url_private.clone())?;
            Some((f, url))
        });
        let state = match job {
            Some(_) => DownloadState::Running,
            None => DownloadState::Failed,
        };
        m.downloads.insert(file_id.to_string(), state);
        job
    };
    if job.is_some() {
        crate::sync::looked_at_file(ctx, file_id);
    }
    ctx.publish();
    job
}

/// Fetches a claimed download and records how it went. Saved: what to say about the folder.
async fn run<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    file_id: String,
    file: FileRecord,
    url: String,
) -> Result<Option<String>, ()> {
    let folder = ctx.media().downloads.clone();
    let mut notice = Err(());
    let state = match fetch(ctx, file, url, folder).await {
        Some((path, said)) => {
            notice = Ok(said);
            // The model first: [`open`] deletes a stored row only for the path it looked at.
            ctx.model
                .lock()
                .unwrap()
                .download_paths
                .insert(file_id.clone(), path.as_path().into());
            if let Some(p) = path.to_str() {
                let _ = ctx.store.lock().unwrap().put_download(&file_id, p);
            }
            DownloadState::Done
        }
        None => DownloadState::Failed,
    };
    ctx.model.lock().unwrap().downloads.insert(file_id, state);
    ctx.publish();
    ctx.downloads_settled.notify_waiters();
    notice
}

/// [`crate::FilesCommand::DownloadAll`]: the files of message `ts` one after another, then one
/// toast for all of them. A second press while it runs does nothing.
pub(crate) fn start_all<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, channel: String, ts: String) {
    if !ctx.media().downloads.available() {
        return;
    }
    let mut files = message_files(ctx, &channel, &ts).unwrap_or_default();
    let key = (channel, ts);
    {
        let mut m = ctx.model.lock().unwrap();
        files.retain(|f| downloadable(f) && !m.hidden_files.hides(&f.id));
        if files.is_empty() || !m.download_batches.insert(key.clone()) {
            return;
        }
    }
    ctx.publish();
    let ctx = ctx.clone();
    tokio::spawn(async move {
        let (mut saved, mut failed, mut notice) = (0, Vec::new(), None);
        for file in files {
            // Signed out: nothing more is fetched or said.
            if *ctx.stop.borrow() {
                return;
            }
            let name = crate::view::file_row(&file).name;
            match save_one(&ctx, file).await {
                Saved::Now(said) => {
                    saved += 1;
                    notice = notice.or(said);
                }
                Saved::Before => {}
                Saved::Failed => failed.push(name),
            }
        }
        if *ctx.stop.borrow() {
            return;
        }
        ctx.model.lock().unwrap().download_batches.remove(&key);
        ctx.publish();
        if let Some(text) = batch_words(saved, &failed, notice) {
            ctx.toast(text, None);
        }
    });
}

/// Whether a file's content can be saved: Slack holds it and names where.
pub(crate) fn downloadable(f: &FileRecord) -> bool {
    !f.kept_outside() && (f.url_private_download.is_some() || f.url_private.is_some())
}

/// How one file of a batch ended.
enum Saved {
    /// Saved by the batch, or by a download it waited for.
    Now(Option<String>),
    /// Already on disk.
    Before,
    Failed,
}

async fn save_one<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, file: FileRecord) -> Saved {
    let id = file.id.clone();
    let mut waited = false;
    loop {
        // Listening before the look, so that an end in between is not missed.
        let settled = ctx.downloads_settled.notified();
        tokio::pin!(settled);
        settled.as_mut().enable();
        let (state, path) = {
            let mut m = ctx.model.lock().unwrap();
            if m.hidden_files.hides(&id) {
                m.downloads.insert(id, DownloadState::Failed);
                drop(m);
                ctx.publish();
                return Saved::Failed;
            }
            (
                m.downloads.get(&id).cloned(),
                m.download_paths.get(&id).cloned(),
            )
        };
        match (state, path) {
            (Some(DownloadState::Running), _) => {
                settled.await;
                waited = true;
            }
            (Some(DownloadState::Done), _) if waited => return Saved::Now(None),
            (Some(DownloadState::Failed), _) if waited => return Saved::Failed,
            // Done can be stale: the file is looked for, off this thread.
            (Some(DownloadState::Done), Some(path)) => {
                let look = path.clone();
                let there = counted_blocking(move || is_file(&look)).await;
                if there.unwrap_or(false) {
                    return Saved::Before;
                }
                forget(&mut ctx.model.lock().unwrap(), &id, &path);
            }
            _ => match claim_download(ctx, &id, Some(file.clone())) {
                Some((file, url)) => {
                    return match run(ctx, id, file, url).await {
                        Ok(said) => Saved::Now(said),
                        Err(()) => Saved::Failed,
                    };
                }
                // Started elsewhere just now: wait for that one.
                None if ctx.model.lock().unwrap().downloads.get(&id)
                    == Some(&DownloadState::Running) => {}
                None => return Saved::Failed,
            },
        }
    }
}

/// The one toast of a batch: "2 files saved. Couldn't save a.pdf". At most two names are
/// given. `None` when there is nothing to say.
fn batch_words(saved: usize, failed: &[String], notice: Option<String>) -> Option<String> {
    let mut parts = Vec::new();
    match saved {
        0 => {}
        1 => parts.push("1 file saved".to_string()),
        n => parts.push(format!("{n} files saved")),
    }
    parts.extend(some_names(failed).map(|names| format!("Couldn't save {names}")));
    parts.extend(notice);
    (!parts.is_empty()).then(|| parts.join(". "))
}

/// `names` as a toast says them: at most two are given. `None` for none.
pub(crate) fn some_names(names: &[String]) -> Option<String> {
    match names {
        [] => None,
        [a] => Some(a.clone()),
        [a, b] => Some(format!("{a} and {b}")),
        [a, b, rest @ ..] => Some(format!("{a}, {b} and {} more", rest.len())),
    }
}

/// Saves `url` under `file`'s name in `folder`. The saved path, and what to say when the chosen
/// folder could not be used.
async fn fetch<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    file: FileRecord,
    url: String,
    folder: DownloadFolder,
) -> Option<(PathBuf, Option<String>)> {
    let to = counted_blocking(move || folder.resolve()).await.ok()?;
    let notice = to.notice();
    let dir = to.dir?;
    let name = clean_name(file.name.as_deref().or(file.title.as_deref()).unwrap_or(""));
    let part = part_path(&dir, &name);
    // Slack's login page instead of the file is refused, unless the file is a page itself.
    let allow_html = is_html(file.mimetype.as_deref());
    // Removes the part when this task is dropped mid-download (quit, sign-out).
    let guard = PartGuard::new(part.clone());
    let got = ctx
        .source
        .download_media(&url, DOWNLOAD_MAX, allow_html, &part)
        .await;
    // The source removes its own part on error: nothing left for the guard to do.
    if got.is_err() {
        guard.claim();
        return None;
    }
    let saved = counted_blocking(move || {
        let saved = finish(&guard.path, &dir, &name).ok();
        guard.claim();
        saved
    })
    .await
    .ok()??;
    Some((saved, notice))
}

/// A regular file (not a link, not a folder) at `path`.
fn is_file(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| m.is_file())
}

/// Marks the stored downloads whose file is still on disk as `Done`, and publishes. A missing
/// file is skipped (its row stays: a drive may come back). The files may be on a dead network
/// drive, so they are looked for on a blocking thread.
pub(crate) fn restore<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>) {
    let ctx = ctx.clone();
    spawn_blocking_counted(move || {
        let rows = crate::sync::disk::load(&ctx, |store| store.downloads());
        let found: Vec<(String, PathBuf)> = rows
            .into_iter()
            .map(|(id, path)| (id, PathBuf::from(path)))
            .filter(|(_, path)| is_file(path))
            .collect();
        let added = apply_restored(&mut ctx.model.lock().unwrap(), found);
        if added {
            ctx.publish();
        }
    });
}

/// Adds the `found` downloads, leaving any started or finished meanwhile. Whether one was added.
fn apply_restored(m: &mut Model, found: Vec<(String, PathBuf)>) -> bool {
    let mut added = false;
    for (id, path) in found {
        if !m.downloads.contains_key(&id) {
            m.downloads.insert(id.clone(), DownloadState::Done);
            m.download_paths.insert(id, path.into());
            added = true;
        }
    }
    added
}

/// What [`open_folder`] says when it cannot.
const NO_FOLDER: &str = "Couldn't open the downloads folder";

/// Forgets download `id` if it is still the one saved as `path` (compared as the same `Arc`, so
/// a newer copy under the same name stays). Whether it did.
fn forget(m: &mut Model, id: &str, path: &Arc<Path>) -> bool {
    let same = m.downloads.get(id) == Some(&DownloadState::Done)
        && m.download_paths
            .get(id)
            .is_some_and(|p| Arc::ptr_eq(p, path));
    if same {
        m.downloads.remove(id);
        m.download_paths.remove(id);
    }
    same
}

/// [`crate::FilesCommand::OpenDownload`]. The stored path is only ever written by our
/// downloader, so a regular file (not a link) at that absolute path is opened, whichever folder
/// is chosen now. Anything else forgets the download so the card offers Download again. When
/// the folder around it is gone too, the stored row stays: a drive may come back. The looking
/// is done on a blocking thread, and no model lock is held over it.
pub(crate) fn open<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, id: String, reveal: bool) {
    let path = ctx.model.lock().unwrap().download_paths.get(&id).cloned();
    let Some(path) = path else {
        return;
    };
    let ctx = ctx.clone();
    spawn_blocking_counted(move || {
        if path.is_absolute() && is_file(&path) {
            crate::sync::looked_at_file(&ctx, &id);
            let action = if reveal {
                OpenAction::Reveal
            } else {
                OpenAction::Open
            };
            ctx.media().opener.run(action, &path);
            return;
        }
        let away = path.is_absolute() && path.parent().is_some_and(|dir| !dir.exists());
        {
            let mut m = ctx.model.lock().unwrap();
            if !forget(&mut m, &id, &path) {
                return;
            }
            // Taken before the model is free: a newer download stores its row after this.
            let store = ctx.store.lock().unwrap();
            drop(m);
            if !away {
                let _ = store.delete_download(&id);
            }
        }
        ctx.publish();
    });
}

/// [`crate::FilesCommand::OpenDownloadsFolder`]: the folder a download would go to now, in the
/// system's file manager. A toast when there is none to show.
pub(crate) fn open_folder<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>) {
    let ctx = ctx.clone();
    let runtime = tokio::runtime::Handle::current();
    spawn_blocking_counted(move || {
        let media = ctx.media();
        let dir = media.downloads.resolve().dir.filter(|d| d.is_dir());
        if !dir.is_some_and(|d| media.opener.run(OpenAction::Open, &d)) {
            // The toast starts its timer on the runtime.
            let _entered = runtime.enter();
            ctx.toast(NO_FOLDER, None);
        }
    });
}

/// A file name safe to save under: no path separator, control or bidi format character, no
/// `..`, no leading dot, at most [`NAME_MAX`] bytes; `download` when nothing is left.
pub(crate) fn clean_name(raw: &str) -> String {
    let mut s: String = raw
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' => '_',
            c if c.is_control() => '_',
            '\u{200E}' | '\u{200F}' | '\u{061C}' => '_',
            '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}' => '_',
            c => c,
        })
        .collect();
    while s.contains("..") {
        s = s.replace("..", ".");
    }
    let mut s = s.trim().trim_start_matches('.').trim().to_string();
    if s.len() > NAME_MAX {
        let mut end = NAME_MAX;
        while !s.is_char_boundary(end) {
            end -= 1;
        }
        s.truncate(end);
    }
    if s.is_empty() { "download".into() } else { s }
}

/// `name`, or with ` (n)` before its extension.
fn numbered(name: &str, n: u32) -> String {
    if n == 0 {
        return name.to_string();
    }
    match name.rfind('.').filter(|&i| i > 0) {
        Some(i) => format!("{} ({n}){}", &name[..i], &name[i..]),
        None => format!("{name} ({n})"),
    }
}

/// The hidden part file a download is written to before it gets its final name.
fn part_path(dir: &Path, name: &str) -> PathBuf {
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let seq = SEQ.fetch_add(1, Ordering::Relaxed);
    dir.join(format!(".{name}.{}-{seq}.part", std::process::id()))
}

/// Removes its part file on drop unless claimed: a download task dropped mid-stream leaves no
/// hidden file behind.
pub(crate) struct PartGuard {
    path: PathBuf,
    claimed: bool,
}

impl PartGuard {
    pub fn new(path: PathBuf) -> Self {
        Self {
            path,
            claimed: false,
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The part was handed on (`finish` removes it itself).
    fn claim(mut self) {
        self.claimed = true;
    }
}

impl Drop for PartGuard {
    fn drop(&mut self) {
        if !self.claimed {
            let _ = fs::remove_file(&self.path);
        }
    }
}

/// Saves `bytes` as `dir/name`, or `name (1)`, `name (2)` and so on when taken.
#[cfg(test)]
pub(crate) fn save(dir: &Path, name: &str, bytes: &[u8]) -> io::Result<PathBuf> {
    let part = part_path(dir, name);
    let r = fs::write(&part, bytes).and_then(|()| finish(&part, dir, name));
    let _ = fs::remove_file(&part);
    r
}

/// Gives the written `part` file its final free name in `dir` and removes the part, which
/// is hard linked under the first free name (a link never overwrites), so a crash leaves at
/// most the part file. The part is removed on failure too.
fn finish(part: &Path, dir: &Path, name: &str) -> io::Result<PathBuf> {
    finish_with(part, dir, name, &|a, b| fs::hard_link(a, b))
}

fn finish_with(
    part: &Path,
    dir: &Path,
    name: &str,
    link: &dyn Fn(&Path, &Path) -> io::Result<()>,
) -> io::Result<PathBuf> {
    let r = quarantine(part).and_then(|()| claim(part, dir, name, link));
    let _ = fs::remove_file(part);
    r
}

/// Links `part` under the first free numbered `name` in `dir`. Where `link` fails for a
/// reason other than a taken name (a folder without hard links or xattrs), the final name is
/// created with `create_new` and the part copied into it.
fn claim(
    part: &Path,
    dir: &Path,
    name: &str,
    link: &dyn Fn(&Path, &Path) -> io::Result<()>,
) -> io::Result<PathBuf> {
    for n in 0..1000 {
        let path = dir.join(numbered(name, n));
        match link(part, &path) {
            Ok(()) => return Ok(path),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
            Err(_) => match copy_new(part, &path) {
                Ok(()) => return Ok(path),
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
                Err(e) => return Err(e),
            },
        }
    }
    Err(io::ErrorKind::AlreadyExists.into())
}

/// Copies `part` into the new file `path`; a failed copy leaves no file.
fn copy_new(part: &Path, path: &Path) -> io::Result<()> {
    let mut to = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)?;
    let r = io::copy(&mut fs::File::open(part)?, &mut to)
        .map(|_| ())
        .and_then(|()| quarantine(path));
    if r.is_err() {
        let _ = fs::remove_file(path);
    }
    r
}

#[cfg(target_os = "macos")]
const QUARANTINE: &std::ffi::CStr = c"com.apple.quarantine";

/// Marks a downloaded file as from the internet, as browsers do, so Gatekeeper checks it
/// before it opens. Set on the part file: its hard link shares the flag.
#[cfg(target_os = "macos")]
fn quarantine(path: &Path) -> io::Result<()> {
    use std::os::unix::ffi::OsStrExt;
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let value = format!("0081;{secs:08x};Rusty Slack;");
    let p = std::ffi::CString::new(path.as_os_str().as_bytes())?;
    // SAFETY: both strings are NUL-terminated and `value` is valid for its length.
    let r = unsafe {
        libc::setxattr(
            p.as_ptr(),
            QUARANTINE.as_ptr(),
            value.as_ptr().cast(),
            value.len(),
            0,
            0,
        )
    };
    if r == 0 {
        return Ok(());
    }
    let e = io::Error::last_os_error();
    // A volume without xattrs (exFAT, a share) cannot carry the flag: save the file anyway.
    if e.raw_os_error() == Some(libc::ENOTSUP) {
        Ok(())
    } else {
        Err(e)
    }
}

#[cfg(not(target_os = "macos"))]
fn quarantine(_: &Path) -> io::Result<()> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn download_name_is_sanitised() {
        assert_eq!(clean_name("report.pdf"), "report.pdf");
        assert_eq!(clean_name("a/b\\c:d.txt"), "a_b_c_d.txt");
        assert_eq!(clean_name("../../etc/passwd"), "_._etc_passwd");
        assert_eq!(clean_name(".hidden"), "hidden");
        assert_eq!(clean_name("a..b"), "a.b");
        assert_eq!(clean_name("..."), "download");
        assert_eq!(clean_name("  "), "download");
        assert_eq!(clean_name(""), "download");
        assert_eq!(clean_name("x\ny"), "x_y");
        // Bidi controls could make `exe.pdf` read as `fdp.exe`.
        assert_eq!(clean_name("a\u{202E}fdp.exe"), "a_fdp.exe");
        assert_eq!(
            clean_name("\u{200E}\u{200F}\u{202A}\u{2066}\u{2069}\u{061C}x"),
            "______x"
        );
        let long = "é".repeat(150);
        let cut = clean_name(&long);
        assert!(cut.len() <= NAME_MAX && cut.chars().all(|c| c == 'é'));
    }

    #[test]
    fn download_names_avoid_clash() {
        let (_tmp, dir) = scratch();
        let names: Vec<String> = ["a.pdf", "a.pdf", "a.pdf", "README", "README", "x.tar.gz"]
            .iter()
            .map(|n| {
                let p = save(&dir, n, b"data").unwrap();
                p.file_name().unwrap().to_str().unwrap().to_string()
            })
            .collect();
        assert_eq!(
            names,
            [
                "a.pdf",
                "a (1).pdf",
                "a (2).pdf",
                "README",
                "README (1)",
                "x.tar.gz"
            ]
        );
        assert_eq!(fs::read(dir.join("a (2).pdf")).unwrap(), b"data");
        // No temporary file left.
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 6);
    }

    /// A temp folder of this test's own, removed when the guard drops: keep it bound.
    fn scratch() -> (tempfile::TempDir, PathBuf) {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().to_path_buf();
        (tmp, dir)
    }

    fn no_link(_: &Path, _: &Path) -> io::Result<()> {
        Err(io::Error::from(io::ErrorKind::PermissionDenied))
    }

    fn saved(m: &mut Model, state: DownloadState, path: &str) -> Arc<Path> {
        let path: Arc<Path> = Path::new(path).into();
        m.downloads.insert("F1".into(), state);
        m.download_paths.insert("F1".into(), path.clone());
        path
    }

    #[test]
    fn a_late_restore_leaves_a_newer_download_alone() {
        let found = || vec![("F1".to_string(), PathBuf::from("/d/old"))];
        let mut m = Model::default();
        m.downloads.insert("F1".into(), DownloadState::Running);
        assert!(!apply_restored(&mut m, found()));
        assert_eq!(m.downloads["F1"], DownloadState::Running);
        assert!(m.download_paths.is_empty());
        saved(&mut m, DownloadState::Done, "/d/new");
        assert!(!apply_restored(&mut m, found()));
        assert_eq!(&*m.download_paths["F1"], Path::new("/d/new"));
        let mut m = Model::default();
        assert!(apply_restored(&mut m, found()));
        assert_eq!(m.downloads["F1"], DownloadState::Done);
    }

    #[test]
    fn forgetting_a_download_keeps_a_newer_one_of_the_same_file() {
        let mut m = Model::default();
        let old = saved(&mut m, DownloadState::Done, "/d/a");
        // Saved again under the same name while the old one was looked for.
        saved(&mut m, DownloadState::Done, "/d/a");
        assert!(!forget(&mut m, "F1", &old));
        assert_eq!(m.downloads["F1"], DownloadState::Done);
        let old = m.download_paths["F1"].clone();
        m.downloads.insert("F1".into(), DownloadState::Running);
        assert!(!forget(&mut m, "F1", &old), "another is on its way");
        m.downloads.insert("F1".into(), DownloadState::Done);
        assert!(forget(&mut m, "F1", &old));
        assert!(m.downloads.is_empty() && m.download_paths.is_empty());
    }

    #[test]
    fn the_toast_of_a_batch_counts_and_names() {
        let words = |saved, failed: &[&str]| {
            let failed: Vec<String> = failed.iter().map(|s| s.to_string()).collect();
            batch_words(saved, &failed, None)
        };
        assert_eq!(words(0, &[]), None);
        assert_eq!(words(1, &[]).as_deref(), Some("1 file saved"));
        assert_eq!(words(3, &[]).as_deref(), Some("3 files saved"));
        assert_eq!(words(0, &["a"]).as_deref(), Some("Couldn't save a"));
        assert_eq!(
            words(0, &["a", "b"]).as_deref(),
            Some("Couldn't save a and b")
        );
        assert_eq!(
            words(2, &["a", "b", "c", "d"]).as_deref(),
            Some("2 files saved. Couldn't save a, b and 2 more")
        );
        let notice = Some("Couldn't use X. Saved to Y.".to_string());
        assert_eq!(
            batch_words(2, &[], notice).as_deref(),
            Some("2 files saved. Couldn't use X. Saved to Y.")
        );
    }

    #[test]
    fn claim_falls_back_without_hard_links() {
        let (_tmp, dir) = scratch();
        let part = dir.join(".a.part");
        fs::write(&part, b"data").unwrap();
        let path = claim(&part, &dir, "a.pdf", &no_link).unwrap();
        assert_eq!(path, dir.join("a.pdf"));
        assert_eq!(fs::read(&path).unwrap(), b"data");
        // A link error that is not a taken name used to fail the download.
        assert!(finish_with(&part, &dir, "b.pdf", &no_link).is_ok());
        assert!(!part.exists(), "part removed");
        assert_eq!(fs::read(dir.join("b.pdf")).unwrap(), b"data");
    }

    #[test]
    fn download_numbering_kept_in_fallback() {
        let (_tmp, dir) = scratch();
        fs::write(dir.join("a.pdf"), b"old").unwrap();
        let part = dir.join(".a.part");
        fs::write(&part, b"new").unwrap();
        let path = claim(&part, &dir, "a.pdf", &no_link).unwrap();
        assert_eq!(path, dir.join("a (1).pdf"));
        assert_eq!(fs::read(&path).unwrap(), b"new");
        assert_eq!(fs::read(dir.join("a.pdf")).unwrap(), b"old");
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn download_is_quarantined() {
        let (_tmp, dir) = scratch();
        let path = save(&dir, "a.zip", b"data").unwrap();
        let value = quarantine_value(&path).expect("quarantine flag set");
        let fields: Vec<&str> = value.split(';').collect();
        assert_eq!(fields[0], "0081");
        assert!(u64::from_str_radix(fields[1], 16).is_ok());
        assert_eq!(fields[2], "Rusty Slack");
    }

    #[cfg(target_os = "macos")]
    fn quarantine_value(path: &Path) -> Option<String> {
        use std::os::unix::ffi::OsStrExt;
        let p = std::ffi::CString::new(path.as_os_str().as_bytes()).unwrap();
        let mut buf = [0u8; 256];
        // SAFETY: both strings are NUL-terminated and `buf` is valid for its length.
        let n = unsafe {
            libc::getxattr(
                p.as_ptr(),
                QUARANTINE.as_ptr(),
                buf.as_mut_ptr().cast(),
                buf.len(),
                0,
                0,
            )
        };
        (n >= 0).then(|| String::from_utf8_lossy(&buf[..n as usize]).into_owned())
    }
}
