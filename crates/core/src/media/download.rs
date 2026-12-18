//! Saving a message's file to the downloads folder (ruling 6).

use super::is_html;
use crate::source::SlackSource;
use crate::sync::Ctx;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

/// Largest file saved.
const DOWNLOAD_MAX: usize = 512 * 1024 * 1024;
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
    let loaded = ctx
        .model
        .lock()
        .unwrap()
        .find(&channel, &ts)
        .map(|r| r.files.clone());
    let files = loaded.or_else(|| {
        let stored = ctx.store.lock().unwrap().message(&channel, &ts);
        stored.ok().flatten().map(|r| r.files)
    });
    let file = files.and_then(|fs| fs.into_iter().find(|f| f.id == file_id));
    let job = {
        let mut m = ctx.model.lock().unwrap();
        if m.downloads.get(&file_id) == Some(&DownloadState::Running) {
            return;
        }
        let job = file
            .zip(ctx.media().downloads_dir.clone())
            .and_then(|(f, dir)| {
                let url = f.url_private_download.clone().or(f.url_private.clone())?;
                Some((f, dir, url))
            });
        let state = match job {
            Some(_) => DownloadState::Running,
            None => DownloadState::Failed,
        };
        m.downloads.insert(file_id.clone(), state);
        job
    };
    ctx.publish();
    let Some((file, dir, url)) = job else {
        return;
    };
    let ctx = ctx.clone();
    tokio::spawn(async move {
        let saved = match ctx.source.get_media(&url, DOWNLOAD_MAX).await {
            // Slack's login page instead of the file, unless the file is a page itself.
            Ok(m) if is_html(m.content_type.as_deref()) && !is_html(file.mimetype.as_deref()) => {
                false
            }
            Ok(m) => {
                let name = clean_name(file.name.as_deref().or(file.title.as_deref()).unwrap_or(""));
                tokio::task::spawn_blocking(move || save(&dir, &name, &m.bytes).is_ok())
                    .await
                    .unwrap_or(false)
            }
            Err(_) => false,
        };
        let state = if saved {
            DownloadState::Done
        } else {
            DownloadState::Failed
        };
        ctx.model.lock().unwrap().downloads.insert(file_id, state);
        ctx.publish();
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

/// Saves `bytes` as `dir/name`, or `name (1)`, `name (2)` and so on when taken. The bytes
/// go to a hidden part file first, which is then hard linked under the first free name (a
/// link never overwrites), so a crash leaves at most the part file.
pub(crate) fn save(dir: &Path, name: &str, bytes: &[u8]) -> io::Result<PathBuf> {
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let seq = SEQ.fetch_add(1, Ordering::Relaxed);
    let part = dir.join(format!(".{name}.{}-{seq}.part", std::process::id()));
    let r = fs::write(&part, bytes)
        .and_then(|()| quarantine(&part))
        .and_then(|()| claim(&part, dir, name));
    let _ = fs::remove_file(&part);
    r
}

/// Links `part` under the first free numbered `name` in `dir`.
fn claim(part: &Path, dir: &Path, name: &str) -> io::Result<PathBuf> {
    for n in 0..1000 {
        let path = dir.join(numbered(name, n));
        match fs::hard_link(part, &path) {
            Ok(()) => return Ok(path),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e),
        }
    }
    Err(io::ErrorKind::AlreadyExists.into())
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
        Ok(())
    } else {
        Err(io::Error::last_os_error())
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
        let dir = std::env::temp_dir().join(format!("slack-core-clash-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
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
        let _ = fs::remove_dir_all(&dir);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn download_is_quarantined() {
        let dir = std::env::temp_dir().join(format!("slack-core-qtn-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = save(&dir, "a.zip", b"data").unwrap();
        let value = quarantine_value(&path).expect("quarantine flag set");
        let fields: Vec<&str> = value.split(';').collect();
        assert_eq!(fields[0], "0081");
        assert!(u64::from_str_radix(fields[1], 16).is_ok());
        assert_eq!(fields[2], "Rusty Slack");
        let _ = fs::remove_dir_all(&dir);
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
