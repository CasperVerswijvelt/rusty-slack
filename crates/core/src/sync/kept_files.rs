//! The files an earlier run left in a composer (`unsent/files.rs`): each is attached again when it
//! is still the file that was chosen, and goes up once its message box is open. Nothing is sent.

use super::Ctx;
use super::uploads::{advance, begin};
use crate::drafts::split_composer_key;
use crate::media::some_names;
use crate::model::Model;
use crate::richtext::Doc;
use crate::source::SlackSource;
use crate::unsent::KeptNewMessage;
use crate::unsent::files::{keep, modified};
use crate::uploads::{NEW_MESSAGE_KEY, Source, UploadState};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use tokio::task::JoinSet;
use tokio::time::{Instant, timeout_at};

/// Files that cannot come back are named together, but wait no longer than this for the others.
const NAMES_WAIT: Duration = Duration::from_secs(2);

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

/// Looks at the files an earlier run left, away from this thread, and uploads them as their boxes
/// open. One toast names those that are gone or changed.
pub(super) fn bring_back<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>) {
    look_with(ctx, Kept::unchanged)
}

/// [`bring_back`]; `look` says whether a file is unchanged. Each is asked on its own: one on a
/// drive that does not answer holds back no other.
fn look_with<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, look: fn(&Kept) -> bool) {
    let (kept, mut gone) = {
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
    if !kept.is_empty() {
        tokio::spawn(start_shown(ctx.clone()));
    } else if gone.is_empty() {
        return;
    }
    let mut looks = JoinSet::new();
    for (at, k) in kept.into_iter().enumerate() {
        looks.spawn_blocking(move || (at, k.local_id, look(&k)));
    }
    let task = ctx.clone();
    ctx.spawn_pending(async move {
        let until = Instant::now() + NAMES_WAIT;
        // In the order of the boxes, whichever answers first.
        let mut late = Vec::new();
        loop {
            let next = crate::idle::counted(looks.join_next());
            let looked = match gone.is_empty() && late.is_empty() {
                true => next.await,
                false => match timeout_at(until, next).await {
                    Ok(looked) => looked,
                    Err(_) => {
                        say(&task, &mut gone, &mut late);
                        continue;
                    }
                },
            };
            match looked {
                Some(Ok((_, local_id, true))) => unchanged(&task, local_id),
                Some(Ok((at, local_id, false))) => {
                    late.extend(take_away(&task, local_id).map(|file| (at, file)))
                }
                Some(Err(_)) => {}
                None => break,
            }
        }
        say(&task, &mut gone, &mut late);
    });
}

/// File `local_id` is still the one that was chosen.
fn unchanged<S: SlackSource + 'static>(ctx: &Ctx<S>, local_id: u64) {
    {
        let mut m = ctx.model.lock().unwrap();
        // Removed meanwhile.
        let Some(key) = m.uploads.strip_of(local_id) else {
            return;
        };
        if let Some(f) = m.uploads.file_mut(&key, local_id) {
            f.state = UploadState::Held { checked: true };
        }
        // The pane opens with its files, also without a text or people of a Send.
        if key == NEW_MESSAGE_KEY && m.kept_new_message.is_none() {
            m.kept_new_message = Some(Arc::new(KeptNewMessage {
                people: Vec::new(),
                doc: Doc::default(),
            }));
        }
    }
    ctx.publish();
}

/// File `local_id` is gone or changed: it leaves its composer. Its key and title.
fn take_away<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    local_id: u64,
) -> Option<(String, String)> {
    let (key, title, sending) = {
        let mut m = ctx.model.lock().unwrap();
        let up = &mut m.uploads;
        let key = up.strip_of(local_id)?;
        let c = up.composers.get_mut(&key)?;
        let sending = c.send.is_some();
        let at = c.files.iter().position(|f| f.local_id == local_id)?;
        let title = c.files[at].title.clone();
        if sending {
            // Sent already with this file shown: that Send ends, and its text goes back.
            c.files[at].state = UploadState::Failed("The file was moved or changed.".into());
        } else {
            c.files.remove(at);
            up.tidy(&key);
        }
        (key, title, sending)
    };
    match sending {
        true => advance(ctx, &key),
        false => ctx.publish(),
    }
    Some((key, title))
}

/// Names the files that cannot come back, and forgets them: those never on disk, then `late`.
fn say<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    gone: &mut Vec<(String, String)>,
    late: &mut Vec<(usize, (String, String))>,
) {
    late.sort_by_key(|(at, _)| *at);
    gone.extend(late.drain(..).map(|(_, file)| file));
    let (keys, names): (Vec<String>, Vec<String>) = gone.drain(..).unzip();
    let keys: Vec<&str> = keys.iter().map(String::as_str).collect();
    keep(ctx, &keys, None);
    if let Some(names) = some_names(&names) {
        ctx.toast(format!("Couldn't bring back {names}"), None);
    }
}

/// Uploads each file held back once its box is due, until none is left.
async fn start_shown<S: SlackSource + 'static>(ctx: Arc<Ctx<S>>) {
    let mut stop = ctx.stop.subscribe();
    loop {
        let (started, left) = {
            let mut m = ctx.model.lock().unwrap();
            let due: Vec<String> = (m.uploads.composers.keys())
                .filter(|key| m.box_due(key))
                .cloned()
                .collect();
            let mut started = false;
            for key in due {
                let c = m.uploads.composers.get_mut(&key);
                for f in c.into_iter().flat_map(|c| &mut c.files) {
                    if matches!(f.state, UploadState::Held { checked: true }) {
                        begin(&ctx, f);
                        started = true;
                    }
                }
            }
            let mut files = m.uploads.composers.values().flat_map(|c| &c.files);
            let left = files.any(|f| matches!(f.state, UploadState::Held { .. }));
            (started, left)
        };
        if started {
            ctx.publish();
        }
        if !left {
            return;
        }
        tokio::select! {
            _ = ctx.published.notified() => {}
            _ = stop.changed() => return,
        }
    }
}

impl Model {
    /// Whether the files of composer `key` may go up: a Send waits for them, or its box is on
    /// screen and its conversation is known to take a send.
    fn box_due(&self, key: &str) -> bool {
        let composer = self.uploads.composers.get(key);
        if composer.is_some_and(|c| c.send.is_some()) {
            return true;
        }
        if self.uploads.no_window {
            return false;
        }
        if key == NEW_MESSAGE_KEY {
            return self.uploads.pane_shown;
        }
        let (channel, root) = split_composer_key(key);
        let shown = match root {
            Some(ts) => self.open.thread.as_ref().is_some_and(|t| t.is(channel, ts)),
            None => self.shown_conversation() == Some(channel),
        };
        shown && self.takes_sends(channel)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::DemoWorkspace;
    use crate::on_view::Prefs;
    use crate::sync::Core;
    use crate::uploads::PendingFile;
    use std::sync::mpsc::{Receiver, channel};

    /// One file is on a drive that does not answer, until the test lets it.
    #[tokio::test]
    async fn a_file_on_a_drive_that_hangs_holds_back_no_other() {
        static HANG: std::sync::Mutex<Option<Receiver<()>>> = std::sync::Mutex::new(None);
        let (core, ctx, _rx) = Core::demo(
            false,
            DemoWorkspace::Main,
            chrono_tz::UTC,
            None.into(),
            Prefs::default(),
            || {},
        );
        let open = ctx.model.lock().unwrap().open.selected.clone().unwrap();
        {
            let mut m = ctx.model.lock().unwrap();
            m.uploads.composers.clear();
            for name in ["hangs.txt", "same.txt", "gone.txt"] {
                let id = m.uploads.next_id();
                let source = Source::Path(name.into());
                let mut f = PendingFile::new(id, name.into(), 3, None, source);
                f.state = UploadState::Held { checked: false };
                let c = m.uploads.composers.entry(open.clone()).or_default();
                c.files.push(f);
            }
        }
        let (hang, held) = channel();
        *HANG.lock().unwrap() = Some(held);
        look_with(&ctx, |k| {
            if k.path.ends_with("hangs.txt") {
                let held = HANG.lock().unwrap().take();
                let _ = held.unwrap().recv();
            }
            !k.path.ends_with("gone.txt")
        });
        let state = |title: &str| {
            let m = ctx.model.lock().unwrap();
            let c = m.uploads.composers.get(&open)?;
            let f = c.files.iter().find(|f| f.title == title)?;
            Some(matches!(f.state, UploadState::Held { checked: false }))
        };
        let until = async |done: &dyn Fn() -> bool| {
            let wait = async {
                while !done() {
                    tokio::time::sleep(Duration::from_millis(5)).await;
                }
            };
            tokio::time::timeout(Duration::from_secs(30), wait)
                .await
                .expect("in time");
        };
        until(&|| state("same.txt") == Some(false) && state("gone.txt").is_none()).await;
        until(&|| core.view().toast.is_some()).await;
        let said = core.view().toast.as_ref().unwrap().text.clone();
        assert_eq!(said, "Couldn't bring back gone.txt");
        assert_eq!(state("hangs.txt"), Some(true));
        drop(hang);
        until(&|| state("hangs.txt") == Some(false)).await;
    }
}
