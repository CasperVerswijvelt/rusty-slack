//! Pending files (D1 to D4): attach and upload at once, remove (cancels), retry, and the Send
//! that posts them as one message. The state is `crate::uploads`.

use super::outgoing::send_local;
use super::serve::{Ctx, SyncError, user_message};
use super::{Command, THREAD_CAP, THREAD_PAGE, records};
use crate::compose::Outgoing;
use crate::drafts::{self, composer_key};
use crate::source::SlackSource;
use crate::uploads::{
    MAX_FILE_BYTES, MAX_FILES, MIXED, NEW_MESSAGE_KEY, PREVIEW_MAX, PendingFile, SendJob, Source,
    UploadState, image_mime, is_stub, pasted_name,
};
use slack_api::{Error as Api, File, FilesShare};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::time::Instant;

/// Upload progress reaches the view at most this often.
const PROGRESS_EVERY: Duration = Duration::from_millis(100);
/// A posted message whose files Slack has not finished is fetched again after these waits,
/// unless a file event came first (CL: 7.5 s doubling to 30 s).
const STUB_RETRIES: [Duration; 3] = [
    Duration::from_millis(7500),
    Duration::from_secs(15),
    Duration::from_secs(30),
];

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
            let retry = ctx
                .model
                .lock()
                .unwrap()
                .uploads
                .file_mut(&key, local_id)
                .is_some_and(|f| matches!(f.state, UploadState::Failed(_)));
            if retry {
                start(ctx, &key, local_id);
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
        let have = c.map_or(0, |c| c.files.len());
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
                .push(PendingFile {
                    local_id,
                    name,
                    size,
                    mime,
                    source,
                    state: UploadState::Queued,
                    task: None,
                    attempt: 0,
                    completed: None,
                    share_refused: false,
                    maybe_shared: false,
                    share_msg_id: None,
                    deleted: false,
                });
            added.push(local_id);
        }
        added
    };
    for id in ids {
        start(ctx, &key, id);
    }
    ctx.publish();
}

/// Starts (or restarts) the upload of pending file `local_id`.
fn start<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, key: &str, local_id: u64) {
    let mut m = ctx.model.lock().unwrap();
    let Some(f) = m.uploads.file_mut(key, local_id) else {
        return;
    };
    f.attempt += 1;
    f.state = UploadState::Queued;
    let job = Job {
        local_id,
        attempt: f.attempt,
        name: f.name.clone(),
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
    size: u64,
}

impl Job {
    /// Changes the file when it is still there and this is its newest attempt.
    fn update<S>(&self, ctx: &Ctx<S>, f: impl FnOnce(&mut PendingFile)) -> bool {
        let mut m = ctx.model.lock().unwrap();
        let Some(key) = m.uploads.key_of(self.local_id) else {
            return false;
        };
        match m
            .uploads
            .file_mut(&key, self.local_id)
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
        let slot = ctx.source.get_upload_url(&job.name, size).await?;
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
    if !job.update(&ctx, |p| {
        p.state = state;
        p.task = None;
    }) {
        return;
    }
    if auth {
        ctx.fail(Api::InvalidAuth.into());
    } else if failed {
        ctx.toast(format!("Couldn't upload {}", job.name), None);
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
/// A file completed without a channel whose share Slack refused is deleted (best effort), so
/// it does not stay behind as a private file.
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
    let orphan = file.as_ref().and_then(PendingFile::orphan_id);
    if let Some(task) = file.and_then(|f| f.task) {
        task.abort();
    }
    if let Some(id) = orphan {
        let ctx = ctx.clone();
        tokio::spawn(async move {
            let _ = ctx.source.delete_file(&id).await;
        });
    }
    ctx.publish();
    advance(ctx, key);
}

/// Drops composer `key` with all its files, unless it is the New message pane's and its Send
/// waits for the conversation.
fn discard<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, key: &str) {
    {
        let mut m = ctx.model.lock().unwrap();
        if m.uploads.opening && key == NEW_MESSAGE_KEY {
            return;
        }
        let Some(c) = m.uploads.composers.remove(key) else {
            return;
        };
        // Never completed: nothing of them is on Slack.
        for task in c.files.into_iter().filter_map(|f| f.task) {
            task.abort();
        }
    }
    ctx.publish();
}

/// On quit: deletes, best effort and within `wait`, every file still in a strip whose share
/// Slack refused (see [`remove`]), so none stays behind as a private file.
pub(super) async fn delete_orphans<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, wait: Duration) {
    // Marked deleted here, so quit's two flushes and a sign-out delete each file once.
    let ids: Vec<String> = {
        let mut m = ctx.model.lock().unwrap();
        m.uploads
            .composers
            .values_mut()
            .flat_map(|c| &mut c.files)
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
        } else {
            c.send = Some(SendJob {
                channel: channel.to_string(),
                thread_ts,
                broadcast,
                out: out.clone(),
                draft: Some(draft),
                completing: false,
            });
        }
    }
    ctx.publish();
    advance(ctx, &key);
    true
}

/// Moves composer `key`'s waiting send on: a failed upload ends it (text back, files kept),
/// no files left sends the text alone, every file uploaded posts them.
pub(super) fn advance<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, key: &str) {
    let mut m = ctx.model.lock().unwrap();
    let Some(c) = m.uploads.composers.get_mut(key) else {
        return;
    };
    if !c.send.as_ref().is_some_and(|j| !j.completing) {
        return;
    }
    if let Some(failed) = c.failed() {
        let name = failed.name.clone();
        let job = c.send.take().expect("checked above");
        m.uploads.restore(key, job.out);
        drop(m);
        return ctx.toast(format!("Couldn't upload {name}"), None);
    }
    if c.files.is_empty() {
        let job = c.send.take().expect("checked above");
        m.uploads.tidy(key);
        drop(m);
        return send_local(
            ctx,
            job.channel,
            job.thread_ts,
            job.out,
            job.broadcast,
            job.draft,
            Vec::new(),
        );
    }
    let files: Option<Vec<Ready>> = c
        .files
        .iter()
        .map(|f| match &f.state {
            UploadState::Uploaded { file_id } => Some(Ready {
                local_id: f.local_id,
                file_id: file_id.clone(),
                name: f.name.clone(),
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
    drop(m);
    ctx.publish();
    tokio::spawn(complete(ctx.clone(), post));
}

/// A send whose files are all uploaded.
struct Post {
    key: String,
    channel: String,
    thread_ts: Option<String>,
    /// A thread reply also sent to the channel.
    broadcast: bool,
    out: Outgoing,
    draft: Option<u64>,
    /// In strip order.
    files: Vec<Ready>,
}

/// An uploaded file of a [`Post`].
struct Ready {
    local_id: u64,
    file_id: String,
    name: String,
    /// Already completed without a channel by an earlier send whose share failed.
    completed: Option<File>,
}

/// One `files.completeUploadExternal` with every file and the text (D1), or for a broadcast
/// (or a retry of one) a channel-less complete then `files.share` (#54). Posted: the files
/// leave the strip, the draft goes, the message shows. Failed: the files stay, the text goes
/// back to the composer.
async fn complete<S: SlackSource + 'static>(ctx: Arc<Ctx<S>>, post: Post) {
    // A document goes as its mrkdwn: the upload call takes text only.
    let custom = ctx.model.lock().unwrap().emoji.clone();
    let comment = post.out.wire_text(&custom);
    let r = if post.broadcast || post.files.iter().any(|f| f.completed.is_some()) {
        share(&ctx, &post, comment.clone()).await
    } else {
        let ids: Vec<(String, String)> = post
            .files
            .iter()
            .map(|f| (f.file_id.clone(), f.name.clone()))
            .collect();
        ctx.source
            .complete_upload(
                &ids,
                Some(&post.channel),
                post.thread_ts.as_deref(),
                comment.as_deref(),
            )
            .await
            .map(|done| (done.files, done.message_ts))
    };
    let sent = r.is_ok();
    {
        let mut m = ctx.model.lock().unwrap();
        if let Some(c) = m.uploads.composers.get_mut(&post.key) {
            c.send = None;
            if sent {
                c.files
                    .retain(|f| !post.files.iter().any(|r| r.local_id == f.local_id));
            }
        }
        if sent {
            m.uploads.tidy(&post.key);
        } else {
            m.uploads.restore(&post.key, post.out.clone());
        }
    }
    let (files, message_ts) = match r {
        Ok(done) => done,
        Err(e) => return ctx.write_failed(e, Some("Couldn't send the files")),
    };
    if let Some(draft) = post.draft
        && let Err(e) = drafts::sent(&ctx, &post.key, draft)
    {
        return ctx.fail(e.into());
    }
    if let Some(ts) = message_ts {
        let msg = slack_api::Message {
            ts,
            user: ctx.model.lock().unwrap().self_id.clone(),
            text: comment.unwrap_or_default(),
            thread_ts: post.thread_ts.clone(),
            subtype: post.broadcast.then(|| "thread_broadcast".into()),
            files: Some(files),
            ..Default::default()
        };
        if let Err(e) = show_posted(&ctx, &post.channel, msg) {
            return ctx.fail(e);
        }
    }
    ctx.publish();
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
        .map(|f| (f.file_id.clone(), f.name.clone()))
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
                        name: Some(r.name.clone()),
                        title: Some(r.name.clone()),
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
                    .file_mut(&post.key, r.local_id)
                    .and_then(|p| p.share_msg_id.clone())
            })
            .collect();
        let id = match ids.first() {
            Some(Some(id)) if ids.iter().all(|i| i.as_ref() == Some(id)) => id.clone(),
            _ => crate::compose::new_client_msg_id(),
        };
        for (r, f) in post.files.iter().zip(&files) {
            if let Some(p) = m.uploads.file_mut(&post.key, r.local_id) {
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
            if let Some(p) = m.uploads.file_mut(&post.key, r.local_id) {
                p.share_refused = refused;
                p.maybe_shared |= !refused;
            }
        }
    }
    Ok((files, Some(ts?).filter(|t| !t.is_empty())))
}

/// Shows the message Slack posted (its echo may have come first), and fetches it again while
/// its files are unfinished.
fn show_posted<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    channel: &str,
    msg: slack_api::Message,
) -> Result<(), SyncError> {
    let root = msg.thread_ts.clone();
    let known = ctx.model.lock().unwrap().find(channel, &msg.ts).is_some();
    if known {
        crate::realtime_messages::on_changed(ctx, channel, msg.clone())?;
    }
    let Some(rec) = records(channel, vec![msg]).pop() else {
        return Ok(());
    };
    let unfinished = rec.files.is_empty() || rec.files.iter().any(is_stub);
    if !known {
        let parent = ctx.model.lock().unwrap().confirmed(rec.clone());
        let recs: Vec<_> = [rec.clone()].into_iter().chain(parent).collect();
        ctx.store.lock().unwrap().put_messages(channel, &recs)?;
    }
    if unfinished {
        tokio::spawn(settle(ctx.clone(), channel.to_string(), rec.ts, root));
    }
    Ok(())
}

/// Fetches message `ts` again after each of [`STUB_RETRIES`] until its files are finished.
async fn settle<S: SlackSource + 'static>(
    ctx: Arc<Ctx<S>>,
    channel: String,
    ts: String,
    root: Option<String>,
) {
    for wait in STUB_RETRIES {
        tokio::time::sleep(wait).await;
        if !refetch(&ctx, &channel, &ts, root.as_deref()).await {
            return;
        }
    }
}

/// Fetches message `ts` (a reply of `root`) and applies it; true while a file of it is still
/// unfinished.
async fn refetch<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    channel: &str,
    ts: &str,
    root: Option<&str>,
) -> bool {
    let found = match root.filter(|r| *r != ts) {
        None => ctx
            .source
            .history_range(channel, Some(ts), Some(ts), true, 1)
            .await
            .ok()
            .and_then(|p| p.messages.into_iter().find(|m| m.ts == ts)),
        Some(root) => find_reply(ctx, channel, root, ts).await,
    };
    let Some(msg) = found else {
        return false;
    };
    let stub = msg.files.as_ref().is_none_or(|files| {
        files
            .iter()
            .any(|f| f.size.unwrap_or(0) == 0 && f.mimetype.as_deref().unwrap_or("").is_empty())
    });
    match crate::realtime_messages::on_changed(ctx, channel, msg) {
        Ok(true) => ctx.publish(),
        Ok(false) => {}
        Err(e) => ctx.fail(e),
    }
    stub
}

/// Reply `ts` of thread `root`. Slack's first page holds the newest replies and each cursor
/// goes older, so a new upload is found at once; an older reply pages back, at most
/// [`THREAD_CAP`] replies deep.
async fn find_reply<S: SlackSource + 'static>(
    ctx: &Ctx<S>,
    channel: &str,
    root: &str,
    ts: &str,
) -> Option<slack_api::Message> {
    let mut cursor: Option<String> = None;
    for _ in 0..THREAD_CAP.div_ceil(THREAD_PAGE as usize) {
        let page = ctx
            .source
            .replies(channel, root, THREAD_PAGE, cursor.as_deref())
            .await
            .ok()?;
        let older = page.next_cursor.filter(|_| page.has_more);
        if let Some(m) = page.messages.into_iter().find(|m| m.ts == ts) {
            return Some(m);
        }
        cursor = Some(older?);
    }
    None
}

/// `file_shared` or `file_change` of `file_id`: a loaded message showing it unfinished is
/// fetched again.
pub(crate) fn file_event<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, file_id: &str) {
    let found = {
        let m = ctx.model.lock().unwrap();
        let has =
            |r: &&slack_store::MessageRecord| r.files.iter().any(|f| f.id == file_id && is_stub(f));
        let channel = m
            .selected
            .as_ref()
            .and_then(|c| m.messages.iter().find(has).map(|r| (c.clone(), r.clone())));
        let thread = || {
            let t = m.thread.as_ref()?;
            let r = t.messages.iter().find(has)?;
            Some((t.channel.clone(), r.clone()))
        };
        channel.or_else(thread)
    };
    let Some((channel, rec)) = found else {
        return;
    };
    let ctx = ctx.clone();
    tokio::spawn(async move {
        refetch(&ctx, &channel, &rec.ts, rec.thread_ts.as_deref()).await;
    });
}

/// The bytes of local preview `key`, under the media cap; `None` when it is not a pending
/// file any more or cannot be read. Never the network, never the disk cache.
pub(crate) async fn local_media<S: SlackSource + 'static>(
    ctx: &Ctx<S>,
    key: &crate::media::MediaKey,
) -> Option<Arc<[u8]>> {
    let source = ctx.model.lock().unwrap().uploads.local_source(key)?;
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
