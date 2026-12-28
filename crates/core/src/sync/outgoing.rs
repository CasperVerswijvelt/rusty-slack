//! Sending what the composer holds, and what becomes of a message that failed.

use super::Command;
use super::serve::Ctx;
use super::writes::{now_ts, post};
use super::{gifs, take_back, uploads};
use crate::compose::{Outgoing, new_client_msg_id};
use crate::drafts::{self, composer_key};
use crate::model::RichSend;
use crate::outbox;
use crate::source::SlackSource;
use crate::take_back::Sent;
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
                .map(|l| l.failed = false)
                .is_some();
            if retry {
                ctx.publish();
                tokio::spawn(post(ctx.clone(), local_id));
            }
        }
        Command::DiscardFailed { local_id } => {
            let mut m = ctx.model.lock().unwrap();
            let at = (m.local.iter()).position(|l| l.id == local_id && l.failed);
            let Some(gone) = at.map(|at| m.take_local(at)) else {
                return;
            };
            drop(m);
            // The draft was kept for it: it goes too, unless edited since.
            let key = composer_key(&gone.rec.channel, gone.rec.thread_ts.as_deref());
            if gone.rich.is_some_and(|r| !r.gifs.is_empty()) {
                crate::unsent::keep_gifs(ctx, &key);
            }
            match gone.draft.map(|draft| drafts::sent(ctx, &key, draft)) {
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
    let key = composer_key(&channel, thread_ts.as_deref());
    ctx.unsaved().taken(&key, &out.typed());
    // Files and GIFs stay attached; the text goes back, as the app has cleared the box.
    if unknown(ctx, &channel) || ctx.refused_send(&channel) {
        return give_back(ctx, &key, out);
    }
    if !uploads::send(ctx, &channel, thread_ts.clone(), &out, broadcast)
        && !gifs::send(ctx, &channel, thread_ts.clone(), &out, broadcast)
    {
        let at = take_back::now_ms();
        let (to, thread, text) = (channel.clone(), thread_ts.clone(), out.clone());
        if let Some(local) = send_outgoing(ctx, to, thread, text, broadcast) {
            ctx.model.lock().unwrap().take_back.sent(Sent {
                local,
                channel,
                thread: thread_ts,
                out,
                at,
                ts: None,
            });
        }
    }
}

/// Whether `channel` is a conversation no longer known, with the toast that says so.
pub(super) fn unknown<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, channel: &str) -> bool {
    let unknown = !ctx.has_conversation(channel);
    if unknown {
        ctx.toast(super::recording::NO_CONVERSATION, None);
    }
    unknown
}

/// Nothing was sent and the app has cleared the box: composer `key` gets `out` back.
pub(super) fn give_back<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, key: &str, out: Outgoing) {
    ctx.model.lock().unwrap().uploads.restore(key, out);
    ctx.publish();
}

/// A send without files: the local message shows at once and posts in the background. A
/// document gets its blocks and a new `client_msg_id` here, kept for a retry. Blank is
/// ignored. Returns the local message's id.
pub(super) fn send_outgoing<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    channel: String,
    thread_ts: Option<String>,
    out: Outgoing,
    broadcast: bool,
) -> Option<u64> {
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

/// [`send_outgoing`] with the draft generation to delete once stored or posted; `None` keeps the
/// draft.
/// With `gifs` (of a document send) the text may be blank.
pub(super) fn send_local<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    channel: String,
    thread_ts: Option<String>,
    out: Outgoing,
    broadcast: bool,
    held: impl Into<outbox::Held>,
    gifs: Vec<slack_api::Gif>,
) -> Option<u64> {
    let held = held.into();
    let emoji = ctx.model.lock().unwrap().emoji.clone();
    let text = out.wire_text(&emoji);
    if text.is_none() && gifs.is_empty() {
        return None;
    }
    let rich = out.doc().map(|doc| RichSend {
        blocks: match text {
            Some(_) => doc.to_blocks(&emoji),
            None => Vec::new(),
        },
        gifs,
        client_msg_id: new_client_msg_id(),
    });
    let used;
    let id = {
        let mut m = ctx.model.lock().unwrap();
        let text = text.unwrap_or_default();
        used = text.clone();
        let id = m.add_local(
            channel,
            thread_ts,
            text,
            broadcast,
            now_ts(ctx),
            held.draft(),
            rich,
        );
        if let Some(local) = m.local_mut(id) {
            local.out = Some(out);
        }
        id
    };
    outbox::keep(ctx, id, held);
    super::used::message(ctx, &used);
    ctx.publish();
    tokio::spawn(post(ctx.clone(), id));
    Some(id)
}
