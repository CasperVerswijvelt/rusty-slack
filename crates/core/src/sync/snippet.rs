//! Sending a snippet (D14 to D17): one upload, then one `files.completeUploadExternal`, which
//! is never repeated by itself. When its answer is lost the message is looked for, as for a
//! recording (`recording.rs`); not found, the send ends in [`SnippetPhase::Unknown`] and the
//! next one from that composer looks again before it posts. The user was told to check: when
//! that look cannot reach back to the lost send, what is asked for is posted.

use super::posted::show_posted;
use super::recording::{
    LOST_WAITS, Look, NO_CONVERSATION, SIGNED_OUT, TAKEN_WAITS, holds, look, since_now, unclear,
};
use super::serve::{Ctx, SyncError, user_message};
use super::uploads::{Post, Ready, message, post_files};
use crate::compose::Outgoing;
use crate::drafts;
use crate::snippet::{
    SnippetDraft, SnippetPhase, SnippetProblem, Uploaded, snippet_file_name, snippet_problem,
};
use crate::source::SlackSource;
use slack_api::{Error as Api, Message};
use std::sync::Arc;
use std::time::Duration;

/// Shown when a changed snippet is sent after an earlier one whose fate was unknown.
const EARLIER: &str =
    "The earlier version was posted after all. Create again to post this one too.";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SnippetCommand {
    /// Posts `draft` as a file in the conversation or thread of composer `key`
    /// ([`crate::composer_key`]); [`crate::ViewState::snippets`] tracks it. The composer's text
    /// and pending files stay. Ignored while one from there runs, or was sent and not
    /// [`SnippetCommand::Seen`]. After a failure it is the retry, of the same or a changed draft.
    /// `from` is the app's own number for it, above 0, and comes back in
    /// [`crate::SnippetSend::from`].
    Send {
        key: String,
        draft: SnippetDraft,
        from: u64,
    },
    /// Stops the send from `key` while it can ([`SnippetPhase::Sending`]).
    Cancel { key: String },
    /// The app has handled the end of send `seq`: it leaves [`crate::ViewState::snippets`].
    Seen { key: String, seq: u64 },
}

pub(super) fn handle<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, cmd: SnippetCommand) {
    let changed = match cmd {
        SnippetCommand::Send { key, draft, from } => send(ctx, key, draft, from),
        SnippetCommand::Cancel { key } => ctx.model.lock().unwrap().snippets.cancel(&key),
        SnippetCommand::Seen { key, seq } => ctx.model.lock().unwrap().snippets.seen(&key, seq),
    };
    if changed {
        ctx.publish();
    }
}

/// [`crate::Command::SignOut`]: every running send ends here.
pub(super) fn end_all<S>(ctx: &Ctx<S>) {
    ctx.model.lock().unwrap().snippets.end_all(SIGNED_OUT);
}

/// One send.
struct Job {
    key: String,
    seq: u64,
    channel: String,
    thread_ts: Option<String>,
    draft: Arc<SnippetDraft>,
}

/// False when it is ignored.
fn send<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    key: String,
    draft: SnippetDraft,
    from: u64,
) -> bool {
    let (channel, root) = drafts::split_composer_key(&key);
    let (channel, thread_ts) = (channel.to_string(), root.map(String::from));
    let known = ctx.has_conversation(&channel);
    let mut m = ctx.model.lock().unwrap();
    let Some(seq) = m.snippets.start(&key, from) else {
        return false;
    };
    let refused = if !m.status.signed_in() {
        Some(SIGNED_OUT)
    } else if !known || m.refuses_sends(&channel) || m.composer_bar(&channel).is_some() {
        Some(NO_CONVERSATION)
    } else {
        snippet_problem(&draft.text).map(SnippetProblem::text)
    };
    if let Some(why) = refused {
        return m.snippets.end(&key, seq, SnippetPhase::Failed(why.into()));
    }
    let job = Job {
        key: key.clone(),
        seq,
        channel,
        thread_ts,
        draft: Arc::new(draft),
    };
    let task = tokio::spawn(run(ctx.clone(), job));
    if let Some(slot) = m.snippets.running(&key, seq) {
        slot.task = Some(task.abort_handle());
    }
    true
}

/// Why no message is known to hold the snippet.
enum Failure {
    /// This call failed, and nothing was posted.
    Api(Api),
    /// Nothing was posted now: this message holds an earlier version.
    Earlier(Box<Message>),
    Unknown,
    /// Nothing was posted: the channel was archived while the bytes went up.
    Archived,
    /// It does not run any more.
    Gone,
}

impl From<Api> for Failure {
    fn from(e: Api) -> Self {
        Self::Api(e)
    }
}

async fn run<S: SlackSource + 'static>(ctx: Arc<Ctx<S>>, job: Job) {
    let mut fatal = None;
    let phase = match deliver(&ctx, &job).await {
        Ok(msg) => {
            super::used::went_out(&ctx);
            fatal = show_posted(&ctx, &job.channel, msg).err();
            SnippetPhase::Sent
        }
        Err(Failure::Earlier(msg)) => {
            fatal = show_posted(&ctx, &job.channel, *msg).err();
            SnippetPhase::Failed(EARLIER.into())
        }
        Err(Failure::Api(e)) if e.code() == Some("snippet_too_large") => {
            SnippetPhase::Failed(SnippetProblem::TooLarge.text().into())
        }
        Err(Failure::Api(e)) => {
            let auth = matches!(e, Api::InvalidAuth);
            let e = SyncError::Api(e);
            let why = user_message(&e);
            fatal = auth.then_some(e);
            SnippetPhase::Failed(why)
        }
        Err(Failure::Archived) => SnippetPhase::Failed(NO_CONVERSATION.into()),
        Err(Failure::Unknown) => SnippetPhase::Unknown,
        Err(Failure::Gone) => return,
    };
    let mut m = ctx.model.lock().unwrap();
    m.snippets.end(&job.key, job.seq, phase);
    drop(m);
    match fatal {
        Some(e) => ctx.fail(e),
        None => ctx.publish(),
    }
}

/// The message that holds the snippet.
async fn deliver<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    job: &Job,
) -> Result<Message, Failure> {
    let name = snippet_file_name(&job.draft.title, job.draft.kind);
    let mut post = Post {
        key: job.key.clone(),
        channel: job.channel.clone(),
        thread_ts: job.thread_ts.clone(),
        broadcast: false,
        out: Outgoing::Text(String::new()),
        draft: None,
        files: Vec::new(),
    };
    if let Some(msg) = find_lost(ctx, job, &post).await? {
        return Ok(msg);
    }
    let kept = {
        let mut m = ctx.model.lock().unwrap();
        let slot = m.snippets.running(&job.key, job.seq).ok_or(Failure::Gone)?;
        slot.uploaded.take_if(|u| u.draft == job.draft)
    };
    let uploaded = match kept {
        Some(uploaded) => uploaded,
        None => Uploaded {
            file_id: upload(ctx, &name, &job.draft).await?,
            draft: job.draft.clone(),
            lost: false,
        },
    };
    let file_id = uploaded.file_id.clone();
    post.files = vec![Ready {
        local_id: 0,
        file_id: file_id.clone(),
        title: name,
        alt: None,
        completed: None,
    }];
    let since = since_now(ctx);
    // From here on a cancel comes too late.
    {
        let mut m = ctx.model.lock().unwrap();
        let archived = m.refuses_sends(&job.channel);
        let slot = m.snippets.running(&job.key, job.seq).ok_or(Failure::Gone)?;
        slot.uploaded = Some(uploaded.clone());
        if archived {
            return Err(Failure::Archived);
        }
        if let Some(send) = &mut slot.send {
            send.phase = SnippetPhase::Sending { can_cancel: false };
        }
    }
    ctx.publish();
    let answer = post_files(ctx, &post, None).await;
    let waits: &[Duration] = {
        let mut m = ctx.model.lock().unwrap();
        let slot = m.snippets.running(&job.key, job.seq).ok_or(Failure::Gone)?;
        // The upload may be gone: a retry uploads again.
        let refused = matches!(&answer, Err(e) if e.code().is_some() && !unclear(e));
        if refused {
            slot.uploaded = None;
        }
        match answer {
            Ok((files, Some(ts))) => {
                drop(m);
                return Ok(message(ctx, &post, ts, None, files));
            }
            // A refusal of a file whose first answer was lost may mean it was posted then.
            Err(e) if !unclear(&e) && !(refused && uploaded.lost) => return Err(e.into()),
            unclear => {
                if slot.lost.is_empty() {
                    slot.since = since.clone();
                }
                if let Some(kept) = &mut slot.uploaded {
                    kept.lost = true;
                }
                if !slot.lost.iter().any(|l| l.file_id == file_id) {
                    slot.lost.push(uploaded);
                }
                if unclear.is_ok() {
                    &TAKEN_WAITS
                } else {
                    &LOST_WAITS
                }
            }
        }
    };
    for wait in waits {
        tokio::time::sleep(*wait).await;
        let files = std::slice::from_ref(&file_id);
        if let Look::Found(msg) = look(ctx, &post, files, &since).await {
            return Ok(*msg);
        }
    }
    Err(Failure::Unknown)
}

/// Uploads the snippet and returns its file id. Slack may not take its type: asked again once
/// without one, it goes out as a text file.
async fn upload<S: SlackSource>(
    ctx: &Ctx<S>,
    name: &str,
    draft: &SnippetDraft,
) -> Result<String, Api> {
    let bytes = draft.text.clone().into_bytes();
    let length = bytes.len() as u64;
    let ask = |kind| ctx.source.get_snippet_upload_url(name, length, kind);
    let slot = match ask(Some(draft.kind.id)).await {
        Err(e) if e.code() == Some("unknown_snippet_type") => ask(None).await?,
        answer => answer?,
    };
    let reader = std::io::Cursor::new(bytes);
    ctx.source
        .upload_bytes(&slot, reader, length, |_| {})
        .await?;
    Ok(slot.file_id)
}

/// Looks for the messages earlier sends from this composer may have made: this snippet's, if
/// it was posted after all. Not posted again while Slack cannot be asked for that.
async fn find_lost<S: SlackSource>(
    ctx: &Ctx<S>,
    job: &Job,
    post: &Post,
) -> Result<Option<Message>, Failure> {
    let (files, since) = {
        let mut m = ctx.model.lock().unwrap();
        let slot = m.snippets.running(&job.key, job.seq).ok_or(Failure::Gone)?;
        let files: Vec<String> = slot.lost.iter().map(|l| l.file_id.clone()).collect();
        (files, slot.since.clone())
    };
    if files.is_empty() {
        return Ok(None);
    }
    let msg = match look(ctx, post, &files, &since).await {
        Look::Found(msg) => msg,
        Look::TooFar => return Ok(None),
        Look::Nothing => {
            let mut m = ctx.model.lock().unwrap();
            let slot = m.snippets.running(&job.key, job.seq).ok_or(Failure::Gone)?;
            slot.lost.clear();
            return Ok(None);
        }
        Look::ThreadOnly | Look::Unknown => {
            let mut m = ctx.model.lock().unwrap();
            let slot = m.snippets.running(&job.key, job.seq).ok_or(Failure::Gone)?;
            return match slot.lost.iter().any(|l| l.draft == job.draft) {
                true => Err(Failure::Unknown),
                false => Ok(None),
            };
        }
    };
    let mut m = ctx.model.lock().unwrap();
    let slot = m.snippets.running(&job.key, job.seq).ok_or(Failure::Gone)?;
    let in_it = |l: &Uploaded| holds(&msg, |f| f == l.file_id);
    if slot.lost.iter().any(|l| in_it(l) && l.draft == job.draft) {
        return Ok(Some(*msg));
    }
    slot.lost.retain(|l| !in_it(l));
    if slot.uploaded.as_ref().is_some_and(in_it) {
        slot.uploaded = None;
    }
    Err(Failure::Earlier(msg))
}
