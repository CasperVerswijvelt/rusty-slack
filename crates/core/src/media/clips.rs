//! Loading a clip to disk so it can be played: one at a time, downloaded once into the team's
//! media folder. The URL and the errors stay in here.

use super::disk::{DiskCache, Pinned};
use super::download::{PartGuard, find_file};
use crate::clip::{ClipKind, clip_kind, clip_url};
use crate::idle::counted_blocking;
use crate::source::SlackSource;
use crate::sync::Ctx;
use sha2::{Digest, Sha256};
use slack_api::MediaError;
use slack_store::FileRecord;
use std::fmt;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use tokio::task::AbortHandle;

/// Clip `file_id` of message `ts` in `channel`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ClipKey {
    pub channel: String,
    pub ts: String,
    pub file_id: String,
}

/// The clip last asked for with [`crate::Command::LoadClip`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClipLoad {
    pub key: ClipKey,
    pub state: ClipLoadState,
    /// A new number for each load asked: tells its answer from an earlier one's.
    pub seq: u64,
}

#[derive(Clone, PartialEq, Eq)]
pub enum ClipLoadState {
    Loading,
    /// The local file to play. It stays on disk until another clip loads, or
    /// [`crate::Command::CancelClip`].
    Ready(PathBuf),
    /// The download failed, or there is no such clip.
    Failed,
    /// Larger than the media cache.
    TooLarge,
    /// The message or file of the clip was deleted, or the message was edited to lose the file,
    /// in whichever conversation; also after `Ready`. The file is no longer kept.
    Gone,
}

/// Leaves the path out, so no log shows it.
impl fmt::Debug for ClipLoadState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            ClipLoadState::Loading => "Loading",
            ClipLoadState::Ready(_) => "Ready(..)",
            ClipLoadState::Failed => "Failed",
            ClipLoadState::TooLarge => "TooLarge",
            ClipLoadState::Gone => "Gone",
        })
    }
}

/// A new load number, never used before in this process: a core that starts over after a
/// Keychain retry must not repeat one the app has seen.
pub(crate) fn next_seq() -> u64 {
    static LAST: AtomicU64 = AtomicU64::new(0);
    LAST.fetch_add(1, Ordering::Relaxed) + 1
}

/// The model's clip load. A task whose `seq` is no longer this one was superseded: its result
/// is dropped.
#[derive(Default)]
pub(crate) struct Clips {
    pub load: Option<ClipLoad>,
    seq: u64,
    task: Option<AbortHandle>,
}

impl Clips {
    /// Stops the running load, if any, and shows `load`; returns its number.
    fn replace(&mut self, load: Option<ClipLoad>) -> u64 {
        if let Some(task) = self.task.take() {
            task.abort();
        }
        self.seq = next_seq();
        self.load = load.map(|l| ClipLoad { seq: self.seq, ..l });
        self.seq
    }

    /// The loaded clip becomes `Gone` when `lost` says so of it; returns the new number.
    fn lose(&mut self, lost: impl FnOnce(&ClipKey) -> bool) -> Option<u64> {
        let load = (self.load.as_ref())
            .filter(|l| l.state != ClipLoadState::Gone && lost(&l.key))?
            .clone();
        let state = ClipLoadState::Gone;
        Some(self.replace(Some(ClipLoad { state, ..load })))
    }

    /// Sign-out: stops the load and forgets the clip.
    pub fn stop(&mut self) {
        self.replace(None);
    }
}

/// What to fetch for a clip, and under which name it is kept.
struct Job {
    url: String,
    name: String,
    /// Known only when the file itself is fetched, not Slack's transcode.
    size: Option<u64>,
}

/// [`crate::Command::LoadClip`]. The same clip still loading goes on.
pub(crate) fn load<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, key: ClipKey) {
    let running = |l: &ClipLoad| l.key == key && l.state == ClipLoadState::Loading;
    if ctx
        .model
        .lock()
        .unwrap()
        .clips
        .load
        .as_ref()
        .is_some_and(running)
    {
        return;
    }
    let loading = ClipLoad {
        key: key.clone(),
        state: ClipLoadState::Loading,
        seq: 0,
    };
    let job = find_file(ctx, &key.channel, &key.ts, &key.file_id).and_then(|f| job(&key, &f));
    let seq = ctx.model.lock().unwrap().clips.replace(Some(loading));
    let disk = ctx.media().clips.clone();
    if let Some(disk) = &disk {
        disk.start(Pinned::Clip, seq);
    }
    let Some((job, disk)) = job.zip(disk) else {
        return show(ctx, seq, ClipLoadState::Failed);
    };
    if job.size.is_some_and(|s| s > disk.cap()) {
        return show(ctx, seq, ClipLoadState::TooLarge);
    }
    let task = tokio::spawn({
        let ctx = ctx.clone();
        async move {
            let state = fetch(&ctx, &disk, seq, job).await;
            show(&ctx, seq, state);
        }
    });
    ctx.model.lock().unwrap().clips.task = Some(task.abort_handle());
}

/// [`crate::Command::CancelClip`]; ignored when another clip was asked for since.
pub(crate) fn cancel<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, key: &ClipKey) {
    let seq = {
        let mut m = ctx.model.lock().unwrap();
        if m.clips.load.as_ref().is_none_or(|l| l.key != *key) {
            return;
        }
        m.clips.replace(None)
    };
    if let Some(disk) = &ctx.media().clips {
        disk.start(Pinned::Clip, seq);
    }
    ctx.publish();
}

/// Something was deleted: when `lost` says it takes the loaded clip's message or file, the clip
/// is [`ClipLoadState::Gone`], its load stops and its file is no longer kept. True then;
/// publishing is the caller's.
pub(crate) fn lose<S>(ctx: &Ctx<S>, lost: impl FnOnce(&ClipKey) -> bool) -> bool {
    let Some(seq) = ctx.model.lock().unwrap().clips.lose(lost) else {
        return false;
    };
    if let Some(disk) = &ctx.media().clips {
        disk.start(Pinned::Clip, seq);
    }
    true
}

/// [`lose`] for a deleted message.
pub(crate) fn lose_message<S>(ctx: &Ctx<S>, channel: &str, ts: &str) -> bool {
    lose(ctx, |k| k.channel == channel && k.ts == ts)
}

/// Publishes `state` for load `seq`, unless another load or a cancel came after it.
fn show<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, seq: u64, state: ClipLoadState) {
    {
        let mut m = ctx.model.lock().unwrap();
        if m.clips.seq != seq {
            return;
        }
        if let Some(load) = &mut m.clips.load {
            load.state = state;
        }
    }
    ctx.publish();
}

/// The clip from disk, else from the source.
async fn fetch<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    disk: &Arc<DiskCache>,
    seq: u64,
    job: Job,
) -> ClipLoadState {
    let Job { url, name, .. } = job;
    let (d, n) = (disk.clone(), name.clone());
    let cached = counted_blocking(move || d.cached(Pinned::Clip, seq, &n)).await;
    if let Ok(Some(path)) = cached {
        return ClipLoadState::Ready(path);
    }
    // Only now: a clip on disk goes straight to `Ready`.
    show(ctx, seq, ClipLoadState::Loading);
    let Some(part) = disk.part(Pinned::Clip, seq, &name) else {
        return ClipLoadState::Failed;
    };
    // Removes the part however this ends; once renamed there is none.
    let guard = PartGuard::new(part);
    let max = usize::try_from(disk.cap()).unwrap_or(usize::MAX);
    let got = ctx
        .source
        .download_media(&url, max, false, guard.path())
        .await;
    match got {
        Ok(_) => {}
        Err(MediaError::TooLarge { .. }) => return ClipLoadState::TooLarge,
        Err(_) => return ClipLoadState::Failed,
    }
    let d = disk.clone();
    let kept = counted_blocking(move || d.keep(Pinned::Clip, seq, guard.path(), &name)).await;
    match kept {
        Ok(Some(path)) => ClipLoadState::Ready(path),
        _ => ClipLoadState::Failed,
    }
}

/// `None` when `f` is no clip or has no URL.
fn job(key: &ClipKey, f: &FileRecord) -> Option<Job> {
    let kind = clip_kind(f)?;
    let url = clip_url(kind, f)?;
    let original = [&f.url_private_download, &f.url_private]
        .into_iter()
        .any(|u| u.as_deref() == Some(url));
    let id = format!("{}\n{}\n{}", key.channel, key.ts, key.file_id);
    Some(Job {
        url: url.to_string(),
        name: format!(
            "{}.{}",
            hex::encode(Sha256::digest(id.as_bytes())),
            extension(kind, f, url, original)
        ),
        size: f.size.filter(|_| original),
    })
}

/// The extensions a clip is saved under: players pick the format by it.
const EXTENSIONS: [&str; 11] = [
    "mp4", "mov", "m4v", "webm", "m4a", "mp3", "aac", "wav", "ogg", "flac", "aiff",
];

/// One of [`EXTENSIONS`], picked by what Slack says of the file (`original`: the file itself
/// is fetched), else by the URL's path, else by the kind. Slack's text only selects.
fn extension(kind: ClipKind, f: &FileRecord, url: &str, original: bool) -> &'static str {
    let known = |s: &str| {
        let s = s.to_ascii_lowercase();
        let s = match s.as_str() {
            "video/quicktime" | "quicktime" => "mov",
            "audio/mpeg" | "audio/mp3" | "mpeg" => "mp3",
            "audio/mp4" | "audio/x-m4a" => "m4a",
            "audio/wave" | "audio/x-wav" => "wav",
            "aif" | "audio/x-aiff" => "aiff",
            s => s.split_once('/').map_or(s, |(_, sub)| sub),
        };
        EXTENSIONS.into_iter().find(|e| *e == s)
    };
    let path = url.split(['?', '#']).next().unwrap_or("");
    let in_url = || known(path.rsplit('/').next()?.rsplit_once('.')?.1);
    let of_file = || {
        let named = f.filetype.as_deref().and_then(known);
        named.or_else(|| f.mimetype.as_deref().and_then(known))
    };
    original
        .then(of_file)
        .flatten()
        .or_else(in_url)
        .unwrap_or(match kind {
            ClipKind::Video => "mp4",
            ClipKind::Audio => "m4a",
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extension_comes_from_the_fixed_list() {
        let name = |filetype: &str, mime: &str, url: &str, aac: Option<&str>| {
            let f = FileRecord {
                filetype: Some(filetype.into()),
                mimetype: Some(mime.into()),
                url_private: Some(url.into()),
                clip: slack_store::ClipRecord {
                    aac: aac.map(Into::into),
                    ..Default::default()
                },
                ..FileRecord::default()
            };
            let key = ClipKey {
                channel: "C1".into(),
                ts: "1.0".into(),
                file_id: "../F1".into(),
            };
            let name = job(&key, &f).unwrap().name;
            let (stem, ext) = name.split_once('.').unwrap();
            assert!(stem.len() == 64 && stem.chars().all(|c| c.is_ascii_hexdigit()));
            assert!(EXTENSIONS.contains(&ext), "{ext}");
            ext.to_string()
        };
        assert_eq!(
            name("mov", "video/quicktime", "https://f/x.mp4", None),
            "mov"
        );
        assert_eq!(name("", "video/quicktime", "https://f/x", None), "mov");
        assert_eq!(name("", "audio/mpeg", "https://f/x", None), "mp3");
        // The URL's own, then the kind's.
        assert_eq!(
            name("sh", "audio/odd", "https://f/a/x.WAV?t=.sh", None),
            "wav"
        );
        assert_eq!(name("sh", "video/../sh", "https://f/x.sh", None), "mp4");
        assert_eq!(
            name("app", "audio/x/../../y", "https://f/x.app/", None),
            "m4a"
        );
        // A transcode is not in the format of the file.
        assert_eq!(
            name(
                "webm",
                "audio/webm",
                "https://f/x.webm",
                Some("https://f/y")
            ),
            "m4a"
        );
        let mp4 = Some("https://f/y.mp4");
        assert_eq!(name("webm", "audio/webm", "https://f/x.webm", mp4), "mp4");
    }

    #[test]
    fn a_ready_path_is_not_printed() {
        let state = ClipLoadState::Ready("/Users/someone/clip.mp4".into());
        assert_eq!(format!("{state:?}"), "Ready(..)");
    }
}
