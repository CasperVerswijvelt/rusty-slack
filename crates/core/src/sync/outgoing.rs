//! Sending what the composer holds, and what becomes of a message that failed.

use super::Command;
use super::serve::Ctx;
use super::writes::{now_ts, post};
use super::{gifs, uploads};
use crate::compose::{Outgoing, new_client_msg_id};
use crate::drafts::{self, composer_key};
use crate::model::RichSend;
use crate::source::SlackSource;
use std::sync::Arc;

pub(super) fn handle<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, cmd: Command) {
    match cmd {
        Command::Send {
            channel,
            thread_ts,
            text,
            broadcast,
        } => send_composer(ctx, channel, thread_ts, Outgoing::Text(text), broadcast),
        Command::SendDoc {
            conversation,
            thread,
            doc,
            broadcast,
        } => send_composer(ctx, conversation, thread, Outgoing::Doc(doc), broadcast),
        Command::RetrySend { local_id } => {
            let channel = {
                let mut m = ctx.model.lock().unwrap();
                m.local_mut(local_id).map(|l| l.rec.channel.clone())
            };
            if channel.is_some_and(|c| ctx.refused_send(&c)) {
                return;
            }
            let retry = ctx
                .model
                .lock()
                .unwrap()
                .local_mut(local_id)
                .filter(|l| l.failed)
                .map(|l| {
                    (l.failed, l.keeps_draft) = (false, false);
                    let key = composer_key(&l.rec.channel, l.rec.thread_ts.as_deref());
                    (key, l.draft)
                });
            if let Some((key, draft)) = retry {
                // On its way again: a draft listed since the refusal leaves the list.
                if draft == Some(ctx.drafts.lock().unwrap().generation(&key)) {
                    drafts::submit(ctx, &key);
                }
                ctx.publish();
                tokio::spawn(post(ctx.clone(), local_id));
            }
        }
        Command::DiscardFailed { local_id } => {
            let mut m = ctx.model.lock().unwrap();
            let at = (m.local.iter()).position(|l| l.id == local_id && l.failed);
            let Some(gone) = at.map(|at| m.local.remove(at)) else {
                return;
            };
            drop(m);
            // The draft was kept for it: it goes too, unless edited since.
            let key = composer_key(&gone.rec.channel, gone.rec.thread_ts.as_deref());
            let draft = gone.draft.filter(|_| !gone.keeps_draft);
            match draft.map(|draft| drafts::sent(ctx, &key, draft)) {
                Some(Err(e)) => ctx.fail(e.into()),
                _ => ctx.publish(),
            }
        }
        _ => {}
    }
}

/// [`Command::Send`] or [`Command::SendDoc`]: with the composer's pending files or GIFs, or
/// alone.
fn send_composer<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    channel: String,
    thread_ts: Option<String>,
    out: Outgoing,
    broadcast: bool,
) {
    // Files and GIFs stay attached; the text goes back, as the app has cleared the box.
    let unknown = !ctx.has_conversation(&channel);
    if unknown {
        ctx.toast(super::recording::NO_CONVERSATION, None);
    }
    if unknown || ctx.refused_send(&channel) {
        let key = composer_key(&channel, thread_ts.as_deref());
        ctx.model.lock().unwrap().uploads.restore(&key, out);
        return ctx.publish();
    }
    if !uploads::send(ctx, &channel, thread_ts.clone(), &out, broadcast)
        && !gifs::send(ctx, &channel, thread_ts.clone(), &out, broadcast)
    {
        send_outgoing(ctx, channel, thread_ts, out, broadcast)
    }
}

/// A send without files: the local message shows at once and posts in the background. A
/// document gets its blocks and a new `client_msg_id` here, kept for a retry. Blank is
/// ignored.
pub(super) fn send_outgoing<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    channel: String,
    thread_ts: Option<String>,
    out: Outgoing,
    broadcast: bool,
) {
    let draft = drafts::submit(ctx, &composer_key(&channel, thread_ts.as_deref()));
    send_local(
        ctx,
        channel,
        thread_ts,
        out,
        broadcast,
        Some(draft),
        Vec::new(),
    )
}

/// [`send_outgoing`] with the draft generation to delete once posted; `None` keeps the draft.
/// With `gifs` (of a document send) the text may be blank.
pub(super) fn send_local<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    channel: String,
    thread_ts: Option<String>,
    out: Outgoing,
    broadcast: bool,
    draft: Option<u64>,
    gifs: Vec<slack_api::Gif>,
) {
    let emoji = ctx.model.lock().unwrap().emoji.clone();
    let text = out.wire_text(&emoji);
    if text.is_none() && gifs.is_empty() {
        return;
    }
    let rich = out.doc().map(|doc| RichSend {
        blocks: match text {
            Some(_) => doc.to_blocks(&emoji),
            None => Vec::new(),
        },
        gifs,
        client_msg_id: new_client_msg_id(),
    });
    let id = ctx.model.lock().unwrap().add_local(
        channel,
        thread_ts,
        text.unwrap_or_default(),
        broadcast,
        now_ts(),
        draft,
        rich,
    );
    ctx.publish();
    tokio::spawn(post(ctx.clone(), id));
}
