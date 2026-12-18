//! Saving a message's file to the downloads folder (ruling 6).

use super::is_html;
use crate::source::SlackSource;
use crate::sync::Ctx;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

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

/// Downloads file `file_id` of loaded message `ts` in `channel`. A file not on a loaded
/// message, or no downloads folder, fails at once.
pub(crate) fn start<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    channel: String,
    ts: String,
    file_id: String,
) {
    let job = {
        let mut m = ctx.model.lock().unwrap();
        if m.downloads.get(&file_id) == Some(&DownloadState::Running) {
            return;
        }
        let file = m.file(&channel, &ts, &file_id).cloned();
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

/// A file name safe to save under: no path separator or control character, no `..`, no
/// leading dot, at most [`NAME_MAX`] bytes; `download` when nothing is left.
pub(crate) fn clean_name(raw: &str) -> String {
    let mut s: String = raw
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' => '_',
            c if c.is_control() => '_',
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

/// Saves `bytes` as `dir/name`, or `name (1)`, `name (2)` and so on when taken. The name is
/// claimed first, the bytes written to a temporary file and renamed over it, so a partial
/// file never shows under the final name.
pub(crate) fn save(dir: &Path, name: &str, bytes: &[u8]) -> io::Result<PathBuf> {
    for n in 0..1000 {
        let name = numbered(name, n);
        let path = dir.join(&name);
        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
        {
            Ok(_) => {
                let part = dir.join(format!(".{name}.part"));
                let r = fs::write(&part, bytes).and_then(|()| fs::rename(&part, &path));
                if r.is_err() {
                    let _ = fs::remove_file(&part);
                    let _ = fs::remove_file(&path);
                }
                return r.map(|()| path);
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e),
        }
    }
    Err(io::ErrorKind::AlreadyExists.into())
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
}
