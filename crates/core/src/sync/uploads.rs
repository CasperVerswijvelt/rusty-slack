//! The uploads of pending files, and the Send that posts them as one message (D1 to D4). They
//! are attached in `attach.rs`; the state is `crate::uploads`.

use super::channel_admin::refusal;
use super::outgoing::send_local;
use super::posted::show_posted;
use super::recording::{self, LOST_WAITS, Look, holds, look, since_now, unclear};
use super::serve::{Ctx, SyncError, user_message};
use super::writes::is_archived;
use crate::a11y::said::upload_failed_words;
use crate::compose::Outgoing;
use crate::drafts::{self, composer_key};
use crate::idle::counted;
use crate::outbox;
use crate::source::SlackSource;
use crate::unsent::files as kept;
use crate::uploads::{Doubt, PendingFile, SendJob, Source, UploadState};
use slack_api::{Error as Api, File, FilesShare, Message};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::time::Instant;

/// Upload progress reaches the view at most this often.
const PROGRESS_EVERY: Duration = Duration::from_millis(100);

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
            Source::Path(p) => counted(tokio::fs::metadata(p))
                .await
                .map_err(|_| None)?
                .len(),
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
                let file = counted(tokio::fs::File::open(&p)).await.map_err(|_| None)?;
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
        Err(None) => UploadState::Failed("Couldn't read the file.".into()),
    };
    let why = match &state {
        UploadState::Failed(why) => Some(why.clone()),
        _ => None,
    };
    let mut title = String::new();
    if !job.update(&ctx, |p| {
        p.state = state;
        p.task = None;
        title = p.title.clone();
    }) {
        return;
    }
    let told = why.filter(|_| told_here(&ctx, job.local_id));
    if auth {
        ctx.fail(Api::InvalidAuth.into());
    } else if let Some(why) = told {
        ctx.toast(upload_failed_words(&title, &why), None);
    } else {
        ctx.publish();
    }
    let key = ctx.model.lock().unwrap().uploads.key_of(job.local_id);
    if let Some(key) = key {
        advance(&ctx, &key);
    }
}

/// Whether the failure of file `local_id` is told as it happens: not of a recording, nor of a
/// file a send waits for, which [`advance`] tells as it ends.
fn told_here<S>(ctx: &Ctx<S>, local_id: u64) -> bool {
    let m = ctx.model.lock().unwrap();
    let key = m.uploads.key_of(local_id);
    let send = key.and_then(|k| m.uploads.composers.get(&k)?.send.as_ref());
    !m.uploads.is_recording(local_id) && send.is_none_or(|j| j.completing)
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

/// [`super::Command::Send`]: false when composer `key` of `channel` has no pending files (a text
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
            unkept: false,
            completing: false,
            posting: Vec::new(),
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
        let other = c.failed().and_then(told);
        let own = recorded.and_then(PendingFile::failure).map(String::from);
        if let Some(why) = own.or(other.is_some().then(|| recording::OTHER_FAILED.into())) {
            let job = c.send.take().expect("checked above");
            up.tidy(key);
            drop(m);
            recording::report(ctx, key, job, Err(why));
            return match other {
                Some(words) => ctx.toast(words, None),
                None => ctx.publish(),
            };
        }
    } else if let Some(words) = c.failed().and_then(told) {
        let job = c.send.take().expect("checked above");
        drop(m);
        outbox::give_back(ctx, key, job.out, job.stored);
        return ctx.toast(words, None);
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
    job.posting = post.files.iter().map(|f| f.local_id).collect();
    let recording = job.recording.clone();
    drop(m);
    // From here Slack may have them: a quit does not bring them back.
    kept::keep(ctx, &[key], None);
    ctx.publish();
    match recording {
        Some(id) => tokio::spawn(recording::complete(ctx.clone(), post, id)),
        None => tokio::spawn(complete(ctx.clone(), post)),
    };
}

/// The toast of a failed file.
fn told(f: &PendingFile) -> Option<String> {
    f.failure().map(|why| upload_failed_words(&f.title, why))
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

/// The message of a [`Post`].
struct Sent {
    /// `None` when Slack did not say which it is.
    msg: Option<Message>,
    /// It is an earlier attempt's: only the files it holds went, and the text when `text`.
    earlier: bool,
    text: bool,
}

/// Why a [`Post`] did not go.
enum Unsent {
    Refused(Api),
    /// It may have gone: these words say so.
    Unsure(&'static str),
}

const UNCONFIRMED: &str =
    "Slack did not confirm the files: they may have been sent. Press Send to check first.";
const CHECK: &str =
    "The files may have been sent. Check the conversation before you press Send again.";
const ALREADY: &str = "The files were sent before. What you changed since is still here.";
const THREAD_ONLY: &str = "The files are in the thread, but not in the channel. \
                           Untick \"Also send to\" or remove the files, then press Send again.";

/// Posts the files. Posted: they leave the strip, the draft goes, the message shows. Failed:
/// the files stay, the text goes back to the composer.
async fn complete<S: SlackSource + 'static>(ctx: Arc<Ctx<S>>, post: Post) {
    let r = deliver(&ctx, &post).await;
    let went = |file_id: &str| match &r {
        Ok(Sent {
            msg: Some(msg),
            earlier: true,
            ..
        }) => holds(msg, |id| id == file_id),
        sent => sent.is_ok(),
    };
    let text_went = matches!(&r, Ok(sent) if sent.text);
    let all_went = text_went && post.files.iter().all(|f| went(&f.file_id));
    let stored = {
        let mut m = ctx.model.lock().unwrap();
        let mut stored = None;
        if let Some(c) = m.uploads.composers.get_mut(&post.key) {
            stored = c.send.take().and_then(|job| job.stored);
            c.files.retain(|f| {
                let posted = post.files.iter().find(|r| r.local_id == f.local_id);
                !posted.is_some_and(|r| went(&r.file_id))
            });
            if r.is_ok() {
                c.doubt = None;
            }
        }
        if text_went {
            m.outbox_gone.extend(stored.take());
        }
        stored
    };
    if text_went {
        kept::keep(&ctx, &[&post.key], None);
    } else {
        outbox::give_back(&ctx, &post.key, post.out.clone(), stored);
    }
    ctx.model.lock().unwrap().uploads.tidy(&post.key);
    let sent = match r {
        Ok(sent) => sent,
        Err(Unsent::Unsure(words)) => return ctx.toast(words, None),
        Err(Unsent::Refused(e)) if is_archived(&e) => return ctx.answered_archived(&post.channel),
        Err(Unsent::Refused(e)) => {
            let words = refusal(&e, "send files here", "Couldn't send the files. Try again.");
            return ctx.write_failed(e, Some(&words));
        }
    };
    super::used::went_out(&ctx);
    if sent.text {
        count_comment(&ctx, &post);
    }
    if let Some(draft) = post.draft.filter(|_| sent.text)
        && let Err(e) = drafts::sent(&ctx, &post.key, draft)
    {
        return ctx.fail(e.into());
    }
    if let Some(msg) = sent.msg
        && let Err(e) = show_posted(&ctx, &post.channel, msg)
    {
        return ctx.fail(e);
    }
    match all_went {
        true => {
            ctx.announce_files_sent(post.files.len());
            ctx.publish()
        }
        false => ctx.toast(ALREADY, None),
    }
}

/// The emoji of the text that went with files.
pub(super) fn count_comment<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, post: &Post) {
    let custom = ctx.model.lock().unwrap().emoji.clone();
    if let Some(text) = post.out.wire_text(&custom) {
        super::used::message(ctx, &text);
    }
}

/// [`post_files`], once it is known that no earlier attempt is there; after a lost answer it
/// looks for the message.
async fn deliver<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, post: &Post) -> Result<Sent, Unsent> {
    let mut lost = Vec::new();
    let mut since = since_now(ctx);
    if let Some(doubt) = doubt_of(ctx, post) {
        match look(ctx, post, &doubt.files, &doubt.since).await {
            Look::Found(msg) => {
                return Ok(Sent {
                    msg: Some(*msg),
                    earlier: true,
                    text: doubt.out == post.out,
                });
            }
            Look::ThreadOnly => return Err(Unsent::Unsure(THREAD_ONLY)),
            Look::Unknown => return Err(Unsent::Unsure(UNCONFIRMED)),
            Look::TooFar if !doubt.told => {
                let told = Doubt {
                    told: true,
                    ..doubt
                };
                set_doubt(ctx, post, Some(told));
                return Err(Unsent::Unsure(CHECK));
            }
            Look::TooFar => (lost, since) = (doubt.files, doubt.since),
            Look::Nothing => set_doubt(ctx, post, None),
        }
    }
    // A document goes as its mrkdwn: the upload call takes text only.
    let custom = ctx.model.lock().unwrap().emoji.clone();
    let comment = post.out.wire_text(&custom);
    let sent = |msg| Sent {
        msg,
        earlier: false,
        text: true,
    };
    match post_files(ctx, post, comment.clone()).await {
        Ok((files, ts)) => {
            let msg = ts.map(|ts| message(ctx, post, ts, comment, files));
            return Ok(sent(msg));
        }
        Err(e) if !unclear(&e) => return Err(Unsent::Refused(e)),
        Err(_) => {}
    }
    let files: Vec<String> = post.files.iter().map(|f| f.file_id.clone()).collect();
    for wait in LOST_WAITS {
        tokio::time::sleep(wait).await;
        if let Look::Found(msg) = look(ctx, post, &files, &since).await {
            return Ok(sent(Some(*msg)));
        }
    }
    lost.extend(files);
    let doubt = Doubt {
        files: lost,
        since,
        out: post.out.clone(),
        told: false,
        marked_before: false,
    };
    set_doubt(ctx, post, Some(doubt));
    Err(Unsent::Unsure(UNCONFIRMED))
}

/// The doubt of the composer, when `post` has one of its files.
fn doubt_of<S>(ctx: &Ctx<S>, post: &Post) -> Option<Doubt> {
    let m = ctx.model.lock().unwrap();
    let doubt = m.uploads.composers.get(&post.key)?.doubt.clone()?;
    let again = |id: &String| post.files.iter().any(|f| f.file_id == *id);
    doubt.files.iter().any(again).then_some(doubt)
}

fn set_doubt<S>(ctx: &Ctx<S>, post: &Post, doubt: Option<Doubt>) {
    if let Some(c) = (ctx.model.lock().unwrap().uploads.composers).get_mut(&post.key) {
        c.doubt = doubt;
    }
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
    mut files: Vec<File>,
) -> Message {
    let user = ctx.model.lock().unwrap().self_id.clone();
    for f in &mut files {
        f.user = f.user.take().or_else(|| user.clone());
    }
    Message {
        ts,
        user,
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
