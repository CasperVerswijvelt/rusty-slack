//! The files an earlier run left in a composer (`unsent/files.rs`): each is attached and uploaded
//! again when it is still the file that was chosen. Nothing is sent.

use super::Ctx;
use super::uploads::{advance, begin};
use crate::media::some_names;
use crate::richtext::Doc;
use crate::source::SlackSource;
use crate::unsent::KeptNewMessage;
use crate::unsent::files::{keep, modified};
use crate::uploads::{NEW_MESSAGE_KEY, Source, UploadState};
use std::path::PathBuf;
use std::sync::Arc;

/// A file as it was attached.
struct Kept {
    local_id: u64,
    path: PathBuf,
    size: u64,
    modified: Option<i64>,
}

impl Kept {
    fn unchanged(&self) -> bool {
        std::fs::metadata(&self.path)
            .is_ok_and(|m| m.is_file() && m.len() == self.size && modified(&m) == self.modified)
    }
}

/// Uploads the files an earlier run left, once a look at the disk, away from this thread, says
/// they are the same. One toast names the others.
pub(super) fn bring_back<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>) {
    let (kept, lost) = {
        let mut m = ctx.model.lock().unwrap();
        let files = m.uploads.composers.values().flat_map(|c| &c.files);
        let kept: Vec<Kept> = files
            .filter_map(|f| match &f.source {
                Source::Path(path) => Some(Kept {
                    local_id: f.local_id,
                    path: path.clone(),
                    size: f.size,
                    modified: f.modified,
                }),
                Source::Bytes(_) => None,
            })
            .collect();
        (kept, std::mem::take(&mut m.uploads.lost))
    };
    if kept.is_empty() && lost.is_empty() {
        return;
    }
    let task = ctx.clone();
    ctx.spawn_pending(async move {
        let look = move || kept.iter().map(|k| (k.local_id, k.unchanged())).collect();
        if let Ok(looked) = tokio::task::spawn_blocking(look).await {
            looked_at(&task, looked, lost);
        }
    });
}

/// `looked`: the files, and whether each is unchanged. `lost`: the composers and names of those
/// that were never on disk.
fn looked_at<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    looked: Vec<(u64, bool)>,
    lost: Vec<(String, String)>,
) {
    let mut gone = lost;
    let mut sends = Vec::new();
    {
        let mut m = ctx.model.lock().unwrap();
        let up = &mut m.uploads;
        for (local_id, unchanged) in looked {
            // Removed meanwhile.
            let Some(key) = up.strip_of(local_id) else {
                continue;
            };
            let sending = up.composers.get(&key).is_some_and(|c| c.send.is_some());
            let Some(f) = up.file_mut(&key, local_id) else {
                continue;
            };
            if unchanged {
                // Else a new description started it already.
                if f.attempt == 0 {
                    begin(ctx, f);
                }
                continue;
            }
            if let Some(task) = f.task.take() {
                task.abort();
            }
            let title = f.title.clone();
            if sending {
                // Sent already with this file shown: that Send ends, and its text goes back.
                f.attempt += 1;
                f.state = UploadState::Failed("The file was moved or changed.".into());
                sends.push(key.clone());
            } else if let Some(c) = up.composers.get_mut(&key) {
                c.files.retain(|f| f.local_id != local_id);
                up.tidy(&key);
            }
            gone.push((key, title));
        }
        // The pane opens with its files, also without a text or people of a Send.
        if up.composers.contains_key(NEW_MESSAGE_KEY) && m.kept_new_message.is_none() {
            m.kept_new_message = Some(Arc::new(KeptNewMessage {
                people: Vec::new(),
                doc: Doc::default(),
            }));
        }
    }
    let keys: Vec<&str> = gone.iter().map(|(key, _)| key.as_str()).collect();
    keep(ctx, &keys, None);
    for key in sends {
        advance(ctx, &key);
    }
    let names: Vec<String> = gone.into_iter().map(|(_, name)| name).collect();
    match some_names(&names) {
        Some(names) => ctx.toast(format!("Could not bring back {names}"), None),
        None => ctx.publish(),
    }
}
