//! Pending files (D1 to D4): attach and upload at once, remove (cancels), retry, and the Send
//! that posts them as one message. The state is `crate::uploads`.
//!
//! [`crate::Command::AttachFiles`]: Adds files to composer `key` ([`composer_key`]) and starts their uploads (D1, D2). Over
//! 10 files in the composer, a file over 1 GB, an empty or unreadable one: nothing is
//! added and a toast says why (D4). The files are read from `paths`, never copied.
//! [`ViewState::pending_files`] shows them; a [`Command::Send`] of that composer posts
//! them with its text as one message, once every upload is done.

use super::Command;
use super::channel_admin::refusal;
use super::outgoing::send_local;
use super::posted::show_posted;
use super::recording;
use super::serve::{Ctx, SyncError, user_message};
use super::writes::is_archived;
use crate::compose::Outgoing;
use crate::drafts::{self, composer_key};
use crate::outbox;
use crate::source::SlackSource;
use crate::unsent;
use crate::uploads::{
    Composer, MAX_FILE_BYTES, MAX_FILES, MIXED, NEW_MESSAGE_KEY, PREVIEW_MAX, PendingFile, SendJob,
    Source, UploadState, image_mime, pasted_name,
};
use slack_api::{Error as Api, File, FilesShare};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::time::Instant;

/// Upload progress reaches the view at most this often.
const PROGRESS_EVERY: Duration = Duration::from_millis(100);

/// A file to add: name, size in bytes, type when known, bytes.
type NewFile = (String, u64, Option<String>, Source);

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
                vec![(name, size, Some(mime), Source::Bytes(bytes.into()))],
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
                Ok(meta) if meta.is_file() => {
                    let mime = image_mime(&name).map(String::from);
                    Ok((name, meta.len(), mime, Source::Path(p)))
                }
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
        } else if let Some((name, ..)) = files.iter().find(|f| f.1 > MAX_FILE_BYTES) {
            Some(format!("Over 1 GB: {name}"))
        } else {
            files
                .iter()
                .find(|f| f.1 == 0)
                .map(|(name, ..)| format!("Empty file: {name}"))
        }
    };
    if let Some(why) = refused {
        return ctx.toast(why, None);
    }
    let ids: Vec<u64> = {
        let mut m = ctx.model.lock().unwrap();
        let mut added = Vec::new();
        for (name, size, mime, source) in files {
            let local_id = m.uploads.next_id();
            m.uploads
                .composers
                .entry(key.clone())
                .or_default()
                .files
                .push(PendingFile::new(local_id, name, size, mime, source));
            added.push(local_id);
        }
        added
    };
    for id in ids {
        start(ctx, id);
    }
    ctx.publish();
}

/// Starts (or restarts) the upload of pending file `local_id`.
pub(super) fn start<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, local_id: u64) {
    if let Some(f) = ctx.model.lock().unwrap().uploads.any_mut(local_id) {
        begin(ctx, f);
    }
}

/// [`start`] with the model locked. An upload that still runs ends, its result is dropped.
pub(super) fn begin<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, f: &mut PendingFile) {
    if let Some(task) = f.task.take() {
        task.abort();
    }
    f.attempt += 1;
    f.state = UploadState::Queued;
    let job = Job {
        local_id: f.local_id,
        attempt: f.attempt,
        name: f.name.clone(),
        alt: f.alt.clone(),
        size: f.size,
    };
    let source = f.source.clone();
    let task = tokio::spawn(upload(ctx.clone(), job, source));
    f.task = Some(task.abort_handle());
}

/// One upload attempt of one pending file.
#[derive(Clone)]
struct Job {
    local_id: u64,
    attempt: u64,
    name: String,
    alt: Option<String>,
    size: u64,
}

impl Job {
    /// Changes the file when it is still there and this is its newest attempt.
    fn update<S>(&self, ctx: &Ctx<S>, f: impl FnOnce(&mut PendingFile)) -> bool {
        let mut m = ctx.model.lock().unwrap();
        match m
            .uploads
            .any_mut(self.local_id)
            .filter(|p| p.attempt == self.attempt)
        {
            Some(p) => {
                f(p);
                true
            }
            None => false,
        }
    }
}

/// Gets a slot, streams the bytes (the file from its path, or the pasted bytes) and records
/// the outcome. Aborting the task drops the request.
async fn upload<S: SlackSource + 'static>(ctx: Arc<Ctx<S>>, job: Job, source: Source) {
    let r: Result<String, Option<Api>> = async {
        // The file may have changed since it was attached: its length now is the one sent.
        let size = match &source {
            // An unreadable file has no API error to show.
            Source::Path(p) => std::fs::metadata(p).map_err(|_| None)?.len(),
            Source::Bytes(_) => job.size,
        };
        if size != job.size {
            job.update(&ctx, |p| p.size = size);
        }
        let alt = job.alt.as_deref();
        let slot = ctx.source.get_upload_url(&job.name, size, alt).await?;
        let progress = progress(ctx.clone(), job.clone());
        match source {
            Source::Path(p) => {
                let file = tokio::fs::File::open(&p).await.map_err(|_| None)?;
                ctx.source.upload_bytes(&slot, file, size, progress).await?
            }
            Source::Bytes(b) => {
                let reader = std::io::Cursor::new(b);
                ctx.source
                    .upload_bytes(&slot, reader, size, progress)
                    .await?
            }
        }
        Ok(slot.file_id)
    }
    .await;
    let mut auth = false;
    let state = match r {
        Ok(file_id) => UploadState::Uploaded { file_id },
        Err(Some(e)) => {
            auth = matches!(e, Api::InvalidAuth);
            UploadState::Failed(user_message(&SyncError::Api(e)))
        }
        Err(None) => UploadState::Failed("The file could not be read.".into()),
    };
    let failed = matches!(state, UploadState::Failed(_));
    let mut title = String::new();
    if !job.update(&ctx, |p| {
        p.state = state;
        p.task = None;
        title = p.title.clone();
    }) {
        return;
    }
    if auth {
        ctx.fail(Api::InvalidAuth.into());
    } else if failed && !ctx.model.lock().unwrap().uploads.is_recording(job.local_id) {
        ctx.toast(format!("Couldn't upload {title}"), None);
    } else {
        ctx.publish();
    }
    let key = ctx.model.lock().unwrap().uploads.key_of(job.local_id);
    if let Some(key) = key {
        advance(&ctx, &key);
    }
}

/// Records bytes sent; publishes at most every [`PROGRESS_EVERY`].
fn progress<S: SlackSource + 'static>(
    ctx: Arc<Ctx<S>>,
    job: Job,
) -> impl Fn(u64) + Send + Sync + 'static {
    let last: Mutex<Option<Instant>> = Mutex::new(None);
    move |sent| {
        let live = job.update(&ctx, |p| {
            if matches!(p.state, UploadState::Queued | UploadState::Uploading { .. }) {
                p.state = UploadState::Uploading { sent };
            }
        });
        let now = Instant::now();
        let due = {
            let mut last = last.lock().unwrap();
            let due = last.is_none_or(|t| now.duration_since(t) >= PROGRESS_EVERY);
            if due {
                *last = Some(now);
            }
            due
        };
        if live && due {
            ctx.publish();
        }
    }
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
    let (files, recorded) = {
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
        m.outbox_gone.extend(c.send.and_then(|job| job.stored));
        (c.files, recorded)
    };
    unsent::keep_gifs(ctx, key);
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

/// [`Command::Send`]: false when composer `key` of `channel` has no pending files (a text
/// send). Else the send waits for the uploads, then posts once.
pub(super) fn send<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    channel: &str,
    thread_ts: Option<String>,
    out: &Outgoing,
    broadcast: bool,
) -> bool {
    let key = composer_key(channel, thread_ts.as_deref());
    // Lock order: drafts before the model.
    let draft = ctx.drafts.lock().unwrap().generation(&key);
    {
        let mut m = ctx.model.lock().unwrap();
        let Some(c) = m
            .uploads
            .composers
            .get_mut(&key)
            .filter(|c| !c.files.is_empty())
        else {
            return false;
        };
        if c.send.is_some() {
            // One send at a time: this text goes back.
            m.uploads.restore(&key, out.clone());
            drop(m);
            ctx.publish();
            return true;
        }
        c.send = Some(SendJob {
            channel: channel.to_string(),
            thread_ts,
            broadcast,
            out: out.clone(),
            draft: Some(draft),
            stored: None,
            completing: false,
            recording: None,
        });
        m.draft_submitted(&key);
    }
    outbox::keep_files(ctx, &key, false);
    ctx.publish();
    advance(ctx, &key);
    true
}

/// Moves composer `key`'s waiting send on: a failed upload ends it (text back, files kept),
/// no files left sends the text alone, every file uploaded posts them. A recording of the send
/// is one more file, the last.
pub(super) fn advance<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, key: &str) {
    let mut m = ctx.model.lock().unwrap();
    // It may have been archived since the Send, while the bytes went up.
    let archived = m.refuses_sends(drafts::split_composer_key(key).0);
    let up = &mut m.uploads;
    let Some(c) = up.composers.get_mut(key) else {
        return;
    };
    let Some(job) = c.send.as_ref().filter(|j| !j.completing) else {
        return;
    };
    let recorded = job
        .recording
        .as_ref()
        .and_then(|id| up.recordings.get(id))
        .map(|r| &r.file);
    if job.recording.is_some() {
        let other = c.failed().map(|f| f.title.clone());
        let own = recorded.and_then(PendingFile::failure).map(String::from);
        if let Some(why) = own.or(other.is_some().then(|| recording::OTHER_FAILED.into())) {
            let job = c.send.take().expect("checked above");
            up.tidy(key);
            drop(m);
            recording::report(ctx, key, job, Err(why));
            return match other {
                Some(name) => ctx.toast(format!("Couldn't upload {name}"), None),
                None => ctx.publish(),
            };
        }
    } else if let Some(failed) = c.failed() {
        let name = failed.title.clone();
        let job = c.send.take().expect("checked above");
        drop(m);
        outbox::give_back(ctx, key, job.out, job.stored);
        return ctx.toast(format!("Couldn't upload {name}"), None);
    }
    let mut all = c.files.iter().chain(recorded);
    if archived && all.all(|f| matches!(f.state, UploadState::Uploaded { .. })) {
        let recorded = job.recording.is_some();
        let job = c.send.take().expect("checked above");
        if recorded {
            up.tidy(key);
            drop(m);
            recording::report(ctx, key, job, Err(recording::NO_CONVERSATION.into()));
        } else {
            drop(m);
            outbox::give_back(ctx, key, job.out, job.stored);
        }
        return ctx.toast(recording::NO_CONVERSATION, None);
    }
    if c.files.is_empty() && recorded.is_none() {
        let job = c.send.take().expect("checked above");
        m.uploads.tidy(key);
        drop(m);
        send_local(
            ctx,
            job.channel,
            job.thread_ts,
            job.out,
            job.broadcast,
            job.draft,
            Vec::new(),
        );
        // The message has a row of its own now.
        ctx.model.lock().unwrap().outbox_gone.extend(job.stored);
        return ctx.publish();
    }
    let files: Option<Vec<Ready>> = c
        .files
        .iter()
        .chain(recorded)
        .map(|f| match &f.state {
            UploadState::Uploaded { file_id } => Some(Ready {
                local_id: f.local_id,
                file_id: file_id.clone(),
                title: f.title.clone(),
                alt: f.alt.clone(),
                completed: f.completed.clone(),
            }),
            _ => None,
        })
        .collect();
    let Some(files) = files else {
        return;
    };
    let job = c.send.as_mut().expect("checked above");
    job.completing = true;
    let post = Post {
        key: key.to_string(),
        channel: job.channel.clone(),
        thread_ts: job.thread_ts.clone(),
        broadcast: job.broadcast && job.thread_ts.is_some(),
        out: job.out.clone(),
        draft: job.draft,
        files,
    };
    let recording = job.recording.clone();
    drop(m);
    ctx.publish();
    match recording {
        Some(id) => tokio::spawn(recording::complete(ctx.clone(), post, id)),
        None => tokio::spawn(complete(ctx.clone(), post)),
    };
}

/// A send whose files are all uploaded.
pub(super) struct Post {
    pub key: String,
    pub channel: String,
    pub thread_ts: Option<String>,
    /// A thread reply also sent to the channel.
    pub broadcast: bool,
    pub out: Outgoing,
    pub draft: Option<u64>,
    /// In strip order.
    pub files: Vec<Ready>,
}

/// An uploaded file of a [`Post`].
pub(super) struct Ready {
    pub local_id: u64,
    pub file_id: String,
    pub title: String,
    pub alt: Option<String>,
    /// Already completed without a channel by an earlier send whose share failed.
    pub completed: Option<File>,
}

/// Posts the files. Posted: they leave the strip, the draft goes, the message shows. Failed:
/// the files stay, the text goes back to the composer.
async fn complete<S: SlackSource + 'static>(ctx: Arc<Ctx<S>>, post: Post) {
    // A document goes as its mrkdwn: the upload call takes text only.
    let custom = ctx.model.lock().unwrap().emoji.clone();
    let comment = post.out.wire_text(&custom);
    let r = post_files(&ctx, &post, comment.clone()).await;
    let sent = r.is_ok();
    let stored = {
        let mut m = ctx.model.lock().unwrap();
        let mut stored = None;
        if let Some(c) = m.uploads.composers.get_mut(&post.key) {
            stored = c.send.take().and_then(|job| job.stored);
            if sent {
                c.files
                    .retain(|f| !post.files.iter().any(|r| r.local_id == f.local_id));
            }
        }
        if sent {
            m.uploads.tidy(&post.key);
            m.outbox_gone.extend(stored.take());
        }
        stored
    };
    if !sent {
        outbox::give_back(&ctx, &post.key, post.out.clone(), stored);
    }
    let (files, message_ts) = match r {
        Ok(done) => done,
        Err(e) if is_archived(&e) => return ctx.answered_archived(&post.channel),
        Err(e) => {
            let words = refusal(&e, "send files here", "Couldn't send the files");
            return ctx.write_failed(e, Some(&words));
        }
    };
    if let Some(draft) = post.draft
        && let Err(e) = drafts::sent(&ctx, &post.key, draft)
    {
        return ctx.fail(e.into());
    }
    if let Some(ts) = message_ts {
        let msg = message(&ctx, &post, ts, comment, files);
        if let Err(e) = show_posted(&ctx, &post.channel, msg) {
            return ctx.fail(e);
        }
    }
    ctx.publish();
}

/// One `files.completeUploadExternal` with every file and the text (D1), or for a broadcast
/// (or a retry of one) a channel-less complete then `files.share` (#54). The files as posted
/// and the message's ts, when Slack says.
pub(super) async fn post_files<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    post: &Post,
    comment: Option<String>,
) -> Result<(Vec<File>, Option<String>), Api> {
    if post.broadcast || post.files.iter().any(|f| f.completed.is_some()) {
        let (files, ts) = share(ctx, post, comment).await?;
        return Ok((as_sent(post, files), ts));
    }
    let ids: Vec<(String, String)> = post
        .files
        .iter()
        .map(|f| (f.file_id.clone(), f.title.clone()))
        .collect();
    let thread = post.thread_ts.as_deref();
    let done = ctx
        .source
        .complete_upload(&ids, Some(&post.channel), thread, comment.as_deref())
        .await?;
    Ok((as_sent(post, done.files), done.message_ts))
}

/// The files of Slack's answer in the order they were sent, with the descriptions they were
/// uploaded with: the answer may leave those out.
fn as_sent(post: &Post, mut files: Vec<File>) -> Vec<File> {
    let at = |f: &File| post.files.iter().position(|r| r.file_id == f.id);
    files.sort_by_key(|f| at(f).unwrap_or(usize::MAX));
    for f in &mut files {
        if f.alt_txt.is_none() {
            f.alt_txt = at(f).and_then(|i| post.files[i].alt.clone());
        }
    }
    files
}

/// The message `ts` that [`post_files`] made.
pub(super) fn message<S>(
    ctx: &Ctx<S>,
    post: &Post,
    ts: String,
    comment: Option<String>,
    files: Vec<File>,
) -> slack_api::Message {
    slack_api::Message {
        ts,
        user: ctx.model.lock().unwrap().self_id.clone(),
        text: comment.unwrap_or_default(),
        thread_ts: post.thread_ts.clone(),
        subtype: post.broadcast.then(|| "thread_broadcast".into()),
        files: Some(files),
        ..Default::default()
    }
}

/// Completes the files not yet completed without a channel (kept on the pending files, so a
/// retry never completes twice), then `files.share` of every file with the text. The files
/// as completed and the message's ts.
async fn share<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    post: &Post,
    comment: Option<String>,
) -> Result<(Vec<File>, Option<String>), Api> {
    let todo: Vec<(String, String)> = post
        .files
        .iter()
        .filter(|f| f.completed.is_none())
        .map(|f| (f.file_id.clone(), f.title.clone()))
        .collect();
    let mut fresh = Vec::new();
    if !todo.is_empty() {
        fresh = ctx
            .source
            .complete_upload(&todo, None, None, None)
            .await?
            .files;
    }
    let files: Vec<File> = post
        .files
        .iter()
        .map(|r| {
            r.completed.clone().unwrap_or_else(|| {
                fresh
                    .iter()
                    .find(|f| f.id == r.file_id)
                    .cloned()
                    .unwrap_or_else(|| File {
                        id: r.file_id.clone(),
                        name: Some(r.title.clone()),
                        title: Some(r.title.clone()),
                        ..File::default()
                    })
            })
        })
        .collect();
    let client_msg_id = {
        let mut m = ctx.model.lock().unwrap();
        // One id per set of files: a retry of the same files reuses it.
        let ids: Vec<Option<String>> = post
            .files
            .iter()
            .map(|r| {
                m.uploads
                    .any_mut(r.local_id)
                    .and_then(|p| p.share_msg_id.clone())
            })
            .collect();
        let id = match ids.first() {
            Some(Some(id)) if ids.iter().all(|i| i.as_ref() == Some(id)) => id.clone(),
            _ => crate::compose::new_client_msg_id(),
        };
        for (r, f) in post.files.iter().zip(&files) {
            if let Some(p) = m.uploads.any_mut(r.local_id) {
                p.completed = Some(f.clone());
                p.share_refused = false;
                p.share_msg_id = Some(id.clone());
            }
        }
        id
    };
    let ts = ctx
        .source
        .share_files(FilesShare {
            files: post.files.iter().map(|f| f.file_id.clone()).collect(),
            channel: post.channel.clone(),
            thread_ts: post.thread_ts.clone(),
            broadcast: post.broadcast,
            comment: comment.unwrap_or_default(),
            client_msg_id,
        })
        .await;
    // Only an `ok: false` answer proves nothing was posted; a lost reply may hide a post.
    if let Err(e) = &ts {
        let refused = matches!(e, Api::Slack { .. } | Api::InvalidAuth);
        let mut m = ctx.model.lock().unwrap();
        for r in &post.files {
            if let Some(p) = m.uploads.any_mut(r.local_id) {
                p.share_refused = refused;
                p.maybe_shared |= !refused;
            }
        }
    }
    Ok((files, Some(ts?).filter(|t| !t.is_empty())))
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
