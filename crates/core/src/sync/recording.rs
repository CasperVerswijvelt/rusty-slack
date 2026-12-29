//! Sending a recording as a file of an ordinary message (`uploads.rs` posts it). Every send
//! ends in one [`RecordingOutcome`]: sent only once its message is known to be on Slack. After
//! an answer that leaves that open, the next attempt looks for the message before it posts.
//! When no look reaches back that far the user is told to check, and the one after posts.
//!
//! [`Command::SendRecording`]: Sends recording `id` (its media file is `path`) with `doc` and the pending files of
//! composer `key` ([`composer_key`]) as one message; `doc` may be empty, a leading `/` is
//! text. Nothing of it uploads before this, and [`ViewState::pending_files`] never lists it.
//! `broadcast` also posts a reply to the conversation. Every one ends in one
//! [`ViewState::recordings_sent`] for `id`, refusals included, which carries the text back
//! on a failure; only sent again while it still runs, it adds none. The file is only read.
//! Retry is this command again: it reuses what was uploaded, and after an unclear failure
//! it first looks for the message.

use super::attach::too_many_files;
use super::file_delete::already_gone;
use super::posted::show_posted;
use super::serve::{Ctx, SyncError, user_message};
use super::uploads::{Post, advance, count_comment, message, post_files, start};
use super::{Command, Shared, THREAD_PAGE};
use crate::compose::Outgoing;
use crate::drafts;
use crate::outbox;
use crate::record::{RecordingStore, recorded_at};
use crate::richtext::Doc;
use crate::source::SlackSource;
use crate::unsent;
use crate::uploads::{
    Doubt, KeptRecording, MAX_FILE_BYTES, MAX_FILES, MIXED, PendingFile, RecordingOutcome, SendJob,
    Source, UploadState, clip_mime, clip_name,
};
use crate::view::ts_num;
use slack_api::{Error as Api, Message};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::mpsc::UnboundedReceiver;

pub(super) const SIGNED_OUT: &str = "You are not signed in to this workspace.";
pub(super) const NO_CONVERSATION: &str = "This conversation is not available.";
const BUSY: &str = "Another message is still being sent here. Try again in a moment.";
const UNREADABLE: &str = "Couldn't read the recording's file.";
const EMPTY: &str = "The recording is empty.";
const TOO_BIG: &str = "The recording is over 1 GB.";
const UNCONFIRMED: &str = "Slack did not confirm it. Try again to check.";
const CHECK: &str = "Slack did not confirm it. Check the conversation before you try again.";
const THREAD_ONLY: &str = "It was sent to the thread, but not to the channel.";
pub(super) const OTHER_FAILED: &str =
    "Couldn't upload another file here. Try that one again or remove it.";
pub(super) const DROPPED: &str = "The message was discarded.";

/// The looks for a message whose answer was lost, and for one Slack took without naming it.
pub(super) const LOST_WAITS: [Duration; 3] = [
    Duration::ZERO,
    Duration::from_secs(1),
    Duration::from_secs(2),
];
pub(super) const TAKEN_WAITS: [Duration; 5] = [
    Duration::ZERO,
    Duration::from_secs(1),
    Duration::from_secs(2),
    Duration::from_secs(4),
    Duration::from_secs(8),
];
/// How far this computer's clock may be ahead of Slack's.
const CLOCK_SLACK: i64 = 600;
/// Messages per page of a look, and the pages after which it gives up.
const LOOK_PAGE: u32 = 100;
const LOOK_PAGES: usize = 10;

pub(super) fn handle<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, cmd: Command) {
    match cmd {
        Command::SendRecording {
            id,
            key,
            path,
            doc,
            broadcast,
        } => send(ctx, id, key, path, doc, broadcast),
        Command::DiscardRecording { id } => discard(ctx, &id),
        _ => {}
    }
}

fn send<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    id: String,
    key: String,
    path: PathBuf,
    doc: Doc,
    broadcast: bool,
) {
    let (channel, root) = drafts::split_composer_key(&key);
    let (channel, thread_ts) = (channel.to_string(), root.map(String::from));
    let known = ctx.has_conversation(&channel);
    ctx.unsaved().taken(&key, &doc.to_draft());
    // Lock order: drafts before the model.
    let draft = ctx.drafts.lock().unwrap().generation(&key);
    let made = recorded_at(&id).unwrap_or_else(chrono::Utc::now);
    let upload = {
        let mut m = ctx.model.lock().unwrap();
        let signed_in = m.status.signed_in();
        let archived = m.refuses_sends(&channel);
        let up = &mut m.uploads;
        // Its own send runs, or did and the app has not looked yet: a second one would post
        // twice. Only this text goes back.
        if up.sends_recording(&id) || ctx.shared.recording_sent(&id) {
            drop(m);
            keep_text(ctx, &key, &doc);
            let mut m = ctx.model.lock().unwrap();
            m.uploads.restore(&key, Outgoing::Doc(doc));
            drop(m);
            return ctx.publish();
        }
        let kept = up.recordings.get(&id).map(|r| &r.file);
        let upload = kept.is_none_or(|f| f.deleted || f.failure().is_some());
        let there = up.composers.get(&key);
        let refused = if !signed_in {
            Some(SIGNED_OUT.to_string())
        } else if !known || archived {
            Some(NO_CONVERSATION.into())
        } else if there.is_some_and(|c| c.send.is_some()) {
            Some(BUSY.into())
        } else if there.is_some_and(|c| !c.gifs.is_empty()) {
            Some(MIXED.into())
        } else if there.is_some_and(|c| c.files.len() >= MAX_FILES) {
            Some(too_many_files())
        } else if there.is_some_and(|c| c.failed().is_some()) {
            Some(OTHER_FAILED.into())
        } else {
            None
        };
        // Once uploaded the file is not needed again.
        let size = match refused {
            Some(why) => Err(why),
            None if upload => size_of(&path).map_err(String::from),
            None => Ok(0),
        };
        let size = match size {
            Ok(size) => size,
            Err(why) => {
                drop(m);
                keep_text(ctx, &key, &doc);
                ctx.shared.report(id, &key, Err(why), Some(doc));
                return ctx.publish();
            }
        };
        let local_id = upload.then(|| {
            let local_id = up.next_id();
            let name = clip_name(&path.to_string_lossy(), made.with_timezone(&ctx.tz()));
            let mime = clip_mime(&name).map(String::from);
            let file = PendingFile::new(local_id, name, size, mime, Source::Path(path));
            // A new upload is a new file on Slack; what an earlier one may have posted stays
            // in doubt.
            let doubt = up.recordings.remove(&id).and_then(|r| r.doubt);
            let key = key.clone();
            let kept = KeptRecording { key, file, doubt };
            up.recordings.insert(id.clone(), kept);
            local_id
        });
        ctx.shared.forget(&id);
        m.draft_submitted(&key);
        m.uploads.composers.entry(key.clone()).or_default().send = Some(SendJob {
            channel,
            thread_ts,
            broadcast,
            out: Outgoing::Doc(doc),
            draft: Some(draft),
            stored: None,
            unkept: false,
            completing: false,
            posting: Vec::new(),
            recording: Some(id),
        });
        local_id
    };
    // What is typed from now on overwrites the draft.
    outbox::keep_files(ctx, &key, false);
    if let Some(local_id) = upload {
        start(ctx, local_id);
    }
    ctx.publish();
    advance(ctx, &key);
}

/// A refused Send's text is in the draft before anything says it came back. A failed write
/// leaves it to the box.
fn keep_text<S>(ctx: &Ctx<S>, key: &str, doc: &Doc) {
    if !doc.is_empty() {
        let _ = drafts::restored(ctx, key, &doc.to_draft());
    }
}

/// Writes into the sidecar beside `file` whether a send of recording `id` may have arrived.
/// A write that fails does not stop the send.
fn remember_send(id: &str, file: &Path, started: bool) {
    let Some(dir) = file.parent() else {
        return;
    };
    if let Err(e) = RecordingStore::new(dir.into()).set_send_started(id, started) {
        eprintln!("recording: the send state was not saved: {}", e.kind());
    }
}

/// What [`remember_send`] last wrote for recording `id`.
fn send_remembered(id: &str, file: &Path) -> bool {
    let store = file.parent().map(|dir| RecordingStore::new(dir.into()));
    store
        .and_then(|s| s.entry(id))
        .is_some_and(|e| e.send_started)
}

/// The size of the recording's file, or why it cannot be sent.
fn size_of(path: &Path) -> Result<u64, &'static str> {
    match std::fs::metadata(path) {
        Ok(meta) if !meta.is_file() => Err(UNREADABLE),
        Ok(meta) if meta.len() == 0 => Err(EMPTY),
        Ok(meta) if meta.len() > MAX_FILE_BYTES => Err(TOO_BIG),
        Ok(meta) => Ok(meta.len()),
        Err(_) => Err(UNREADABLE),
    }
}

/// Forgets recording `id`, unless a send of it runs. A private file of it left on Slack goes
/// too, best effort, when no message can hold it.
fn discard<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, id: &str) {
    let kept = {
        let mut m = ctx.model.lock().unwrap();
        if m.uploads.sends_recording(id) {
            return;
        }
        m.uploads.recordings.remove(id)
    };
    let Some(KeptRecording { file, doubt, .. }) = kept else {
        return;
    };
    if let Some(orphan) = file.orphan_id().filter(|_| doubt.is_none()) {
        let ctx = ctx.clone();
        tokio::spawn(async move {
            let _ = ctx.source.delete_file(&orphan).await;
        });
    }
    if let Some(task) = file.task {
        task.abort();
    }
}

impl Shared {
    /// Adds how the send of recording `id` ended, in place of its earlier one, so the list
    /// holds at most one per recording. The next publish shows it.
    fn report(&self, id: String, key: &str, result: Result<(), String>, text: Option<Doc>) {
        let mut outcomes = self.recordings_sent.lock().unwrap();
        outcomes.retain(|o| o.id != id);
        outcomes.push(|seq| RecordingOutcome {
            seq,
            id,
            key: key.to_string(),
            result,
            text: text.filter(|doc| !doc.is_empty()),
        });
    }

    fn forget(&self, id: &str) {
        let mut outcomes = self.recordings_sent.lock().unwrap();
        outcomes.retain(|o| o.id != id);
    }

    /// Recording `id` was sent and the app has not said it knows.
    fn recording_sent(&self, id: &str) -> bool {
        let outcomes = self.recordings_sent.lock().unwrap().list();
        outcomes.iter().any(|o| o.id == id && o.result.is_ok())
    }
}

/// Ends `job`, a send with a recording that was taken out of composer `key`; its text goes
/// back unless it was sent, into the stored draft first. The caller does not hold the model.
pub(super) fn report<S>(ctx: &Ctx<S>, key: &str, job: SendJob, result: Result<(), String>) {
    let text = match &result {
        Ok(()) => None,
        Err(_) => job.out.doc().cloned(),
    };
    if let Some(row) = job.stored {
        let gone = match &text {
            Some(_) => outbox::in_draft(ctx, key, &job.out, Some(row)),
            None => Some(row),
        };
        ctx.model.lock().unwrap().outbox_gone.extend(gone);
    }
    unsent::files::keep(ctx, &[key], job.stored);
    if let Some(id) = job.recording {
        ctx.shared.report(id, key, result, text);
    }
}

/// [`Command::SignOut`]: every running send of a recording ends here.
pub(super) fn end_all<S>(ctx: &Ctx<S>) {
    let jobs: Vec<(String, SendJob)> = {
        let mut m = ctx.model.lock().unwrap();
        let composers = m.uploads.composers.iter_mut();
        composers
            .filter_map(|(key, c)| {
                let job = c.send.take_if(|j| j.recording.is_some())?;
                Some((key.clone(), job))
            })
            .collect()
    };
    for (key, job) in jobs {
        report(ctx, &key, job, Err(SIGNED_OUT.into()));
    }
}

/// Answers a [`Command::SendRecording`] no signed-in core will handle; ignores any other.
pub(super) fn refuse_signed_out(shared: &Shared, cmd: Command) {
    if let Command::SendRecording { id, key, doc, .. } = cmd {
        shared.report(id, &key, Err(SIGNED_OUT.into()), Some(doc));
        shared.republish(|_| {});
    }
}

/// The core ends: answers what is still queued. What comes later, [`super::Core::send`] does.
pub(super) fn refuse_queued(rx: &mut UnboundedReceiver<Command>, shared: &Shared) {
    rx.close();
    while let Ok(cmd) = rx.try_recv() {
        refuse_signed_out(shared, cmd);
    }
}

/// The message that holds the recording.
struct Sent {
    msg: Message,
    /// It is an earlier attempt's: only the files it holds went, and the text when `text`.
    earlier: bool,
    text: bool,
}

/// Why nothing was sent, as far as known.
struct Failure {
    why: String,
    /// The session ended.
    auth: bool,
    /// The sidecar's mark may go: this attempt posted nothing for certain, and no send the
    /// mark stands for is still open.
    unmark: bool,
}

impl From<&str> for Failure {
    fn from(why: &str) -> Self {
        Failure {
            why: why.into(),
            auth: false,
            unmark: false,
        }
    }
}

/// Posts recording `id` with the other files of `post`, and reports how it ended.
pub(super) async fn complete<S: SlackSource + 'static>(ctx: Arc<Ctx<S>>, post: Post, id: String) {
    let r = deliver(&ctx, &post, &id).await;
    // The mark goes before the failure is reported, and outside the lock: the write syncs.
    if matches!(&r, Err(failure) if failure.unmark)
        && let Some(file) = sending_file(&ctx, &post.key, &id)
    {
        remember_send(&id, &file, false);
    }
    // Text that did not go is in the draft before anything says so.
    if matches!(&r, Ok(sent) if !sent.text) {
        outbox::keep_sent_text(&ctx, &post.key);
    }
    // A sign-out may have ended it already.
    let own = |j: &mut SendJob| j.recording.as_deref() == Some(&id);
    match &r {
        Ok(sent) => {
            let mut m = ctx.model.lock().unwrap();
            let up = &mut m.uploads;
            let Some(c) = up.composers.get_mut(&post.key) else {
                return;
            };
            let Some(job) = c.send.take_if(own) else {
                return;
            };
            let holds = |id: &str| holds(&sent.msg, |f| f == id);
            c.files.retain(|f| {
                let posted = post.files.iter().find(|p| p.local_id == f.local_id);
                !posted.is_some_and(|p| !sent.earlier || holds(&p.file_id))
            });
            up.recordings.remove(&id);
            let left = job.out.doc().filter(|_| !sent.text).cloned();
            ctx.shared.report(id, &post.key, Ok(()), left);
            up.tidy(&post.key);
            m.outbox_gone.extend(job.stored);
        }
        Err(failure) => {
            let job = {
                let mut m = ctx.model.lock().unwrap();
                let composer = m.uploads.composers.get_mut(&post.key);
                composer.and_then(|c| c.send.take_if(own))
            };
            let Some(job) = job else {
                return;
            };
            report(&ctx, &post.key, job, Err(failure.why.clone()));
            ctx.model.lock().unwrap().uploads.tidy(&post.key);
        }
    }
    unsent::files::keep(&ctx, &[&post.key], None);
    let sent = match r {
        Ok(sent) => sent,
        Err(Failure { auth: true, .. }) => return ctx.fail(Api::InvalidAuth.into()),
        Err(_) => return ctx.publish(),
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
    match show_posted(&ctx, &post.channel, sent.msg) {
        Ok(()) => ctx.publish(),
        Err(e) => ctx.fail(e),
    }
}

/// The file of recording `id` while the composer `key` still sends it.
fn sending_file<S: SlackSource>(ctx: &Ctx<S>, key: &str, id: &str) -> Option<PathBuf> {
    let m = ctx.model.lock().unwrap();
    let job = m.uploads.composers.get(key)?.send.as_ref()?;
    let kept = m.uploads.recordings.get(id);
    match (job.recording.as_deref() == Some(id), &kept?.file.source) {
        (true, Source::Path(file)) => Some(file.clone()),
        _ => None,
    }
}

async fn deliver<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    post: &Post,
    id: &str,
) -> Result<Sent, Failure> {
    let (mut doubt, file_id, source) = {
        let m = ctx.model.lock().unwrap();
        let kept = m.uploads.recordings.get(id);
        let file_id = kept.and_then(|r| match &r.file.state {
            UploadState::Uploaded { file_id } => Some(file_id.clone()),
            _ => None,
        });
        let source = kept.map(|r| r.file.source.clone());
        (kept.and_then(|r| r.doubt.clone()), file_id, source)
    };
    let Some(file_id) = file_id else {
        return Err(UNREADABLE.into());
    };
    let mut settled = true;
    if let Some(doubt) = &mut doubt {
        match look(ctx, post, &doubt.files, &doubt.since).await {
            Look::Found(msg) => {
                return Ok(Sent {
                    msg: *msg,
                    earlier: true,
                    text: doubt.out == post.out,
                });
            }
            Look::ThreadOnly => return Err(THREAD_ONLY.into()),
            Look::Unknown => return Err(UNCONFIRMED.into()),
            Look::TooFar if !doubt.told => {
                let mut m = ctx.model.lock().unwrap();
                let kept = m.uploads.recordings.get_mut(id);
                if let Some(kept) = kept.and_then(|r| r.doubt.as_mut()) {
                    kept.told = true;
                }
                return Err(CHECK.into());
            }
            Look::TooFar => settled = false,
            Look::Nothing => doubt.since = since_now(ctx),
        }
    }
    // A mark that was there before this run's attempts stands for a send no look here can
    // find. One they made, a look that reached far enough has just answered for.
    let marked = match &source {
        Some(Source::Path(file)) => send_remembered(id, file),
        _ => false,
    };
    let unmark = !marked || settled && doubt.as_ref().is_some_and(|d| !d.marked_before);
    let mut doubt = doubt.unwrap_or_else(|| Doubt {
        files: Vec::new(),
        since: since_now(ctx),
        out: post.out.clone(),
        told: false,
        marked_before: marked,
    });
    // A document goes as its mrkdwn: the upload call takes text only.
    let custom = ctx.model.lock().unwrap().emoji.clone();
    let comment = post.out.wire_text(&custom);
    // On disk before the call: a quit from here on must not look like a send never made.
    if let Some(Source::Path(file)) = &source {
        remember_send(id, file, true);
    }
    let waits: &[Duration] = match post_files(ctx, post, comment.clone()).await {
        Ok((files, Some(ts))) => {
            return Ok(Sent {
                msg: message(ctx, post, ts, comment, files),
                earlier: false,
                text: true,
            });
        }
        Ok((_, None)) => &TAKEN_WAITS,
        Err(e) if unclear(&e) => &LOST_WAITS,
        Err(e) => {
            let failure = refused(ctx, id, e);
            return Err(Failure { unmark, ..failure });
        }
    };
    if !doubt.files.contains(&file_id) {
        doubt.files.push(file_id);
    }
    doubt.out = post.out.clone();
    doubt.told = false;
    if let Some(kept) = ctx.model.lock().unwrap().uploads.recordings.get_mut(id) {
        kept.doubt = Some(doubt.clone());
    }
    for wait in waits {
        tokio::time::sleep(*wait).await;
        if let Look::Found(msg) = look(ctx, post, &doubt.files, &doubt.since).await {
            return Ok(Sent {
                msg: *msg,
                earlier: false,
                text: true,
            });
        }
    }
    Err(UNCONFIRMED.into())
}

/// The answer does not say whether something was posted. Slack documents that these codes
/// may come after part of the work was done.
pub(super) fn unclear(e: &Api) -> bool {
    let partly = |code: &str| {
        matches!(
            code,
            "internal_error" | "fatal_error" | "service_unavailable" | "request_timeout"
        )
    };
    e.may_have_run() || matches!(e, Api::Slack { code } if partly(code))
}

/// Slack refused the post. When it may be because the upload is gone, a retry uploads again.
fn refused<S>(ctx: &Ctx<S>, id: &str, e: Api) -> Failure {
    let auth = matches!(e, Api::InvalidAuth);
    let gone = already_gone(&e);
    let refused = matches!(e, Api::Slack { .. });
    let why = user_message(&SyncError::Api(e));
    if let Some(kept) = ctx.model.lock().unwrap().uploads.recordings.get_mut(id)
        && (gone || refused && kept.file.completed.is_none())
    {
        kept.file.state = UploadState::Failed(why.clone());
    }
    Failure {
        why,
        auth,
        unmark: false,
    }
}

/// The `since` of a send that starts now.
pub(super) fn since_now<S: SlackSource>(ctx: &Ctx<S>) -> String {
    since(chrono::Utc::now().timestamp() + ctx.source.clock_offset())
}

/// The `since` of a send that started at `secs`.
pub(super) fn since(secs: i64) -> String {
    format!("{}.000000", secs - CLOCK_SLACK)
}

/// What a look for a message whose answer was lost found.
pub(super) enum Look {
    Found(Box<Message>),
    /// A reply holds it, but it is not in the conversation too, as asked.
    ThreadOnly,
    Nothing,
    /// There is too much to look through, or Slack does not show it: asking again gives the
    /// same.
    TooFar,
    /// Slack could not be asked.
    Unknown,
}

/// Looks where `post` goes for a message, not older than `since`, that holds one of `files`.
pub(super) async fn look<S: SlackSource>(
    ctx: &Ctx<S>,
    post: &Post,
    files: &[String],
    since: &str,
) -> Look {
    let root = post.thread_ts.as_deref();
    let ours = |m: &Message| holds(m, |id| files.iter().any(|f| f == id));
    let found = look_for(ctx, &post.channel, root, ours, since).await;
    match found {
        Look::Found(_) if post.broadcast => {
            match look_for(ctx, &post.channel, None, ours, since).await {
                Look::Nothing => Look::ThreadOnly,
                // The thread holds it already.
                Look::TooFar => Look::Unknown,
                other => other,
            }
        }
        found => found,
    }
}

/// Looks for the message that is `ours` through conversation `channel`, or its thread `root`,
/// from the newest message back to `since`.
pub(super) async fn look_for<S: SlackSource>(
    ctx: &Ctx<S>,
    channel: &str,
    root: Option<&str>,
    ours: impl Fn(&Message) -> bool,
    since: &str,
) -> Look {
    let mut before: Option<String> = None;
    for _ in 0..LOOK_PAGES {
        let at = before.as_deref();
        let page = match root {
            Some(root) => ctx.source.replies(channel, root, THREAD_PAGE, at).await,
            None => {
                let page = ctx
                    .source
                    .history_range(channel, None, at, false, LOOK_PAGE);
                page.await
            }
        };
        let page = match page {
            Ok(page) => page,
            Err(e) if e.code().is_some() && !unclear(&e) => return Look::TooFar,
            Err(_) => return Look::Unknown,
        };
        let oldest = page
            .messages
            .iter()
            .map(|m| m.ts.clone())
            .filter(|ts| Some(ts.as_str()) != root)
            .min_by_key(|ts| ts_num(ts));
        if let Some(msg) = page.messages.into_iter().find(|m| ours(m)) {
            return Look::Found(Box::new(msg));
        }
        let past = oldest.as_ref().is_none_or(|ts| ts_num(ts) < ts_num(since));
        if past || !page.has_more {
            return Look::Nothing;
        }
        before = match root {
            Some(_) => page.next_cursor,
            None => oldest,
        };
        if before.is_none() {
            return Look::TooFar;
        }
    }
    Look::TooFar
}

pub(super) fn holds(msg: &Message, is: impl Fn(&str) -> bool) -> bool {
    msg.files.iter().flatten().any(|f| is(&f.id))
}
