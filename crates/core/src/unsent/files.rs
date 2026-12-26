//! The files waiting in a composer, kept by path: the next start attaches and uploads them again
//! (`sync/kept_files.rs`). While a Send waits for them they are in its outbox row with its text;
//! once it posts them they are nowhere, as Slack may have them. Paths are private: never logged.

use crate::model::Model;
use crate::sync::Ctx;
use crate::uploads::{PendingFile, Source, UploadState, image_mime};
use serde::{Deserialize, Serialize};
use slack_store::Store;
use std::fs::Metadata;
use std::time::UNIX_EPOCH;

/// A composer's files are under this and its key.
pub(super) const FILES: &str = "files:";

/// In the order of the strip. An upload's id is never kept.
#[derive(Serialize, Deserialize)]
struct SavedFile {
    /// `None` for pasted bytes, which no file holds: only the name comes back, to say so.
    path: Option<String>,
    name: String,
    title: String,
    alt: Option<String>,
    size: u64,
    modified: Option<i64>,
    added_at: i64,
}

impl SavedFile {
    fn of(f: &PendingFile) -> SavedFile {
        SavedFile {
            path: match &f.source {
                Source::Path(p) => p.to_str().map(String::from),
                Source::Bytes(_) => None,
            },
            name: f.name.clone(),
            title: f.title.clone(),
            alt: f.alt.clone(),
            size: f.size,
            modified: f.modified,
            added_at: f.added_at,
        }
    }
}

/// The name of the files composer `key` holds.
pub(crate) fn name(key: &str) -> String {
    format!("{FILES}{key}")
}

/// When a file was last changed, in nanoseconds since 1970.
pub(crate) fn modified(meta: &Metadata) -> Option<i64> {
    let nanos = |d: std::time::Duration| d.as_nanos() as i64;
    Some(match meta.modified().ok()?.duration_since(UNIX_EPOCH) {
        Ok(after) => nanos(after),
        Err(before) => -nanos(before.duration()),
    })
}

/// The stored form of `files`; `None` for none.
pub(crate) fn json<'a>(files: impl IntoIterator<Item = &'a PendingFile>) -> Option<String> {
    let saved: Vec<SavedFile> = files.into_iter().map(SavedFile::of).collect();
    (!saved.is_empty()).then(|| serde_json::to_string(&saved).ok())?
}

/// Writes where the files of composers `keys` are now, in one transaction. `ended`: the outbox
/// row of a Send that ended, which holds them no more.
pub(crate) fn keep<S>(ctx: &Ctx<S>, keys: &[&str], ended: Option<i64>) {
    let m = ctx.model.lock().unwrap();
    write(&m, &ctx.store.lock().unwrap(), keys, ended);
}

/// [`keep`] with the model and the store at hand.
pub(crate) fn write(m: &Model, store: &Store, keys: &[&str], ended: Option<i64>) {
    let _ = store.in_one_write(|| {
        if let Some(row) = ended {
            store.set_outbox_rich(row, None)?;
        }
        for key in keys {
            let composer = m.uploads.composers.get(*key);
            let send = composer.and_then(|c| c.send.as_ref());
            let posting = send.map_or(&[][..], |j| &j.posting);
            let files = composer.into_iter().flat_map(|c| &c.files);
            let held = json(files.filter(|f| !posting.contains(&f.local_id)));
            let row = send.and_then(|j| Some((j.stored?, j.completing)));
            let (box_, sending) = match row {
                Some((_, false)) => (None, held),
                _ => (held, None),
            };
            store.set_unsent(&name(key), box_.as_deref())?;
            if let Some((row, _)) = row {
                store.set_outbox_rich(row, sending.as_deref())?;
            }
        }
        Ok(())
    });
}

/// The files `sent`, of an outbox row an earlier run left, wait in composer `key` again.
pub(crate) fn put_back(store: &Store, key: &str, sent: &str) -> slack_store::Result<()> {
    let name = name(key);
    let mut rows = store.unsent()?.into_iter();
    let held = rows.find(|(n, _)| *n == name).map(|(_, value)| value);
    let read = |value: &str| serde_json::from_str::<Vec<SavedFile>>(value).unwrap_or_default();
    let mut files = read(sent);
    files.extend(held.iter().flat_map(|h| read(h)));
    if files.is_empty() {
        return Ok(());
    }
    store.set_unsent(&name, serde_json::to_string(&files).ok().as_deref())
}

/// What an earlier run left in composer `key`. Nothing looks at the disk or uploads yet.
pub(super) fn load(m: &mut Model, key: &str, value: &str) {
    for saved in serde_json::from_str::<Vec<SavedFile>>(value).unwrap_or_default() {
        let Some(path) = saved.path else {
            m.uploads.lost.push((key.into(), saved.title));
            continue;
        };
        let mime = image_mime(&saved.name).map(String::from);
        let source = Source::Path(path.into());
        let id = m.uploads.next_id();
        let mut file = PendingFile::new(id, saved.name, saved.size, mime, source);
        file.title = saved.title;
        file.alt = saved.alt;
        file.modified = saved.modified;
        file.added_at = saved.added_at;
        file.state = UploadState::Held { checked: false };
        let composer = m.uploads.composers.entry(key.into()).or_default();
        composer.files.push(file);
    }
}
