//! The files of a composer: attach and upload at once, remove (cancels), retry (D1 to D4). The
//! uploads and the Send are `uploads.rs`, the state is `crate::uploads`.
//!
//! [`crate::Command::AttachFiles`]: Adds files to composer `key` ([`composer_key`]) and starts their uploads (D1, D2). Over
//! 10 files in the composer, a file over 1 GB, an empty or unreadable one: nothing is
//! added and a toast says why (D4). The files are read from `paths`, never copied.
//! [`ViewState::pending_files`] shows them; a [`Command::Send`] of that composer posts
//! them with its text as one message, once every upload is done.

use super::Command;
use super::recording;
use super::serve::Ctx;
use super::uploads::{advance, start};
use crate::drafts;
use crate::source::SlackSource;
use crate::unsent::{self, files as kept, files::modified};
use crate::uploads::{
    Composer, MAX_FILE_BYTES, MAX_FILES, MIXED, NEW_MESSAGE_KEY, PREVIEW_MAX, PendingFile, Source,
    UploadState, image_mime, pasted_name,
};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

/// A file to add.
struct NewFile {
    name: String,
    size: u64,
    mime: Option<String>,
    source: Source,
    /// [`PendingFile::modified`].
    modified: Option<i64>,
}

pub(super) fn handle<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, cmd: Command) {
    match cmd {
        Command::AttachFiles { key, paths } => match from_paths(paths) {
            Ok(files) => attach(ctx, key, files),
            Err(why) => ctx.toast(why, None),
        },
        Command::AttachBytes {
            key,
            name,
            bytes,
            mime,
        } => {
            let name = name
                .unwrap_or_else(|| pasted_name(&mime, chrono::Utc::now().with_timezone(&ctx.tz())));
            let size = bytes.len() as u64;
            attach(
                ctx,
                key,
                vec![NewFile {
                    name,
                    size,
                    mime: Some(mime),
                    source: Source::Bytes(bytes.into()),
                    modified: None,
                }],
            );
        }
        Command::RemovePending { key, local_id } => remove(ctx, &key, local_id),
        Command::DiscardPending { key } => discard(ctx, &key),
        Command::RetryPending { key, local_id } => {
            // No bytes go up: the upload stays failed, to retry later.
            if ctx.refused_send(drafts::split_composer_key(&key).0) {
                return;
            }
            let retry = ctx
                .model
                .lock()
                .unwrap()
                .uploads
                .file_mut(&key, local_id)
                .is_some_and(|f| matches!(f.state, UploadState::Failed(_)));
            if retry {
                start(ctx, local_id);
                ctx.publish();
            }
        }
        _ => {}
    }
}

/// The chosen files, or why none can be added.
fn from_paths(paths: Vec<PathBuf>) -> Result<Vec<NewFile>, String> {
    paths
        .into_iter()
        .map(|p| {
            let name = p
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            match std::fs::metadata(&p) {
                Ok(meta) if meta.is_file() => Ok(NewFile {
                    mime: image_mime(&name).map(String::from),
                    name,
                    size: meta.len(),
                    source: Source::Path(p),
                    modified: modified(&meta),
                }),
                _ => Err(format!("Couldn't open {name}")),
            }
        })
        .collect()
}

/// Why a composer takes no more files (D4).
pub(super) fn too_many_files() -> String {
    format!("You can attach up to {MAX_FILES} files to a message")
}

/// Adds `files` to composer `key` and starts their uploads, or refuses them all (D4).
fn attach<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, key: String, files: Vec<NewFile>) {
    let refused = {
        let m = ctx.model.lock().unwrap();
        let c = m.uploads.composers.get(&key);
        let have = c.map_or(0, Composer::sending_files);
        if c.is_some_and(|c| !c.gifs.is_empty()) {
            Some(MIXED.into())
        } else if have + files.len() > MAX_FILES {
            Some(too_many_files())
        } else if let Some(f) = files.iter().find(|f| f.size > MAX_FILE_BYTES) {
            Some(format!("Over 1 GB: {}", f.name))
        } else {
            let empty = files.iter().find(|f| f.size == 0);
            empty.map(|f| format!("Empty file: {}", f.name))
        }
    };
    if let Some(why) = refused {
        return ctx.toast(why, None);
    }
    let ids: Vec<u64> = {
        let mut m = ctx.model.lock().unwrap();
        let mut added = Vec::new();
        for new in files {
            let local_id = m.uploads.next_id();
            let mut file = PendingFile::new(local_id, new.name, new.size, new.mime, new.source);
            file.modified = new.modified;
            let c = m.uploads.composers.entry(key.clone()).or_default();
            c.files.push(file);
            added.push(local_id);
        }
        added
    };
    kept::keep(ctx, &[&key], None);
    for id in ids {
        start(ctx, id);
    }
    ctx.publish();
}

/// Drops pending GIF or file `local_id` and cancels its upload, unless its message is being posted.
fn remove<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, key: &str, local_id: u64) {
    let file = {
        let mut m = ctx.model.lock().unwrap();
        let Some(c) = m.uploads.composers.get_mut(key) else {
            return;
        };
        if c.send.as_ref().is_some_and(|s| s.completing) {
            return;
        }
        c.gifs.retain(|g| g.local_id != local_id);
        let at = c.files.iter().position(|f| f.local_id == local_id);
        let file = at.map(|at| c.files.remove(at));
        m.uploads.tidy(key);
        file
    };
    unsent::keep_gifs(ctx, key);
    kept::keep(ctx, &[key], None);
    if let Some(file) = file {
        drop_file(ctx, file);
    }
    ctx.publish();
    advance(ctx, key);
}

/// Cancels the upload of a file taken out of its strip. One completed without a channel whose
/// share Slack refused is deleted (best effort), so it does not stay behind as a private file.
fn drop_file<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, file: PendingFile) {
    let orphan = file.orphan_id();
    if let Some(task) = file.task {
        task.abort();
    }
    if let Some(id) = orphan {
        let ctx = ctx.clone();
        tokio::spawn(async move {
            let _ = ctx.source.delete_file(&id).await;
        });
    }
}

/// Drops composer `key` with all its files, unless it is the New message pane's and its Send
/// waits for the conversation, or a recording is being posted from it.
fn discard<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, key: &str) {
    if key == NEW_MESSAGE_KEY {
        if ctx.model.lock().unwrap().uploads.opening {
            return;
        }
        unsent::drop_new_message(ctx);
    }
    let (files, recorded, stored) = {
        let mut m = ctx.model.lock().unwrap();
        let posting = |c: &Composer| {
            let job = c.send.as_ref();
            job.is_some_and(|j| j.recording.is_some() && j.completing)
        };
        if m.uploads.composers.get(key).is_some_and(posting) {
            return;
        }
        let Some(mut c) = m.uploads.composers.remove(key) else {
            return;
        };
        let recorded = c.send.take_if(|j| j.recording.is_some());
        let stored = c.send.and_then(|job| job.stored);
        m.outbox_gone.extend(stored);
        (c.files, recorded, stored)
    };
    unsent::keep_gifs(ctx, key);
    kept::keep(ctx, &[key], stored);
    if let Some(job) = recorded {
        recording::report(ctx, key, job, Err(recording::DROPPED.into()));
    }
    for file in files {
        drop_file(ctx, file);
    }
    ctx.publish();
}

/// On quit: deletes, best effort and within `wait`, every file still in a strip whose share
/// Slack refused (see [`drop_file`]), so none stays behind as a private file.
pub(super) async fn delete_orphans<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, wait: Duration) {
    // Marked deleted here, so quit's two flushes and a sign-out delete each file once.
    let ids: Vec<String> = {
        let mut m = ctx.model.lock().unwrap();
        let up = &mut m.uploads;
        let strips = up.composers.values_mut().flat_map(|c| &mut c.files);
        // A recording that may be in a message is no orphan.
        let recordings = up.recordings.values_mut().filter(|r| r.doubt.is_none());
        strips
            .chain(recordings.map(|r| &mut r.file))
            .filter_map(|f| {
                let id = f.orphan_id()?;
                f.deleted = true;
                Some(id)
            })
            .collect()
    };
    let mut set = tokio::task::JoinSet::new();
    for id in ids {
        let ctx = ctx.clone();
        set.spawn(async move {
            let _ = ctx.source.delete_file(&id).await;
        });
    }
    let _ = tokio::time::timeout(wait, async { while set.join_next().await.is_some() {} }).await;
}

/// The bytes of local preview `key`, under the media cap; `None` when it is not a pending
/// file any more or cannot be read. Never the network, never the disk cache.
pub(crate) async fn local_media<S: SlackSource + 'static>(
    ctx: &Ctx<S>,
    key: &crate::media::MediaKey,
) -> Option<Arc<[u8]>> {
    let source = {
        let m = ctx.model.lock().unwrap();
        if let Some(bytes) = m.emoji_add.preview_bytes(key) {
            return Some(bytes);
        }
        m.uploads.local_source(key)?
    };
    match source {
        Source::Bytes(b) => (b.len() as u64 <= PREVIEW_MAX).then_some(b),
        Source::Path(p) => tokio::task::spawn_blocking(move || {
            let len = std::fs::metadata(&p).ok()?.len();
            (len <= PREVIEW_MAX)
                .then(|| std::fs::read(&p).ok())
                .flatten()
                .map(Arc::from)
        })
        .await
        .ok()
        .flatten(),
    }
}
