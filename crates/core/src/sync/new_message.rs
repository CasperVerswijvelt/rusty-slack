//! The New message pane's Send: it waits for the conversation to open, then the pane's files
//! move there and go as any composer's do (`uploads.rs`).

use super::Ctx;
use super::serve::{open_recorded, send_outgoing};
use super::uploads::advance;
use crate::compose::Outgoing;
use crate::drafts::composer_key;
use crate::source::SlackSource;
use crate::uploads::{Composer, NEW_MESSAGE_KEY, SendJob};
use std::sync::Arc;

/// Marks the New message pane's Send as waiting for its conversation; false while one does.
pub(super) fn start_opening<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>) -> bool {
    let mut m = ctx.model.lock().unwrap();
    !std::mem::replace(&mut m.uploads.opening, true)
}

/// The New message pane's Send did not open a conversation: it all stays in the pane.
pub(super) fn open_failed<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>) {
    ctx.model.lock().unwrap().uploads.end_opening(None);
    ctx.publish();
}

/// Conversation `id` is there for the New message pane's Send: its files move to `id`'s
/// composer and go from there, so a failure ends as in any channel. A composer that already
/// holds files would post them along: then nothing is sent.
pub(super) fn deliver<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, id: String, out: Outgoing) {
    let key = composer_key(&id, None);
    let files = {
        let mut m = ctx.model.lock().unwrap();
        let pane = m.uploads.composers.remove(NEW_MESSAGE_KEY);
        match pane {
            Some(c) if m.uploads.composers.contains_key(&key) => {
                m.uploads.composers.insert(NEW_MESSAGE_KEY.into(), c);
                m.uploads.end_opening(None);
                drop(m);
                return ctx.toast(
                    "That conversation has files waiting. Send or remove them there first.",
                    None,
                );
            }
            Some(c) => {
                let send = SendJob {
                    channel: id.clone(),
                    thread_ts: None,
                    broadcast: false,
                    out: out.clone(),
                    draft: None,
                    completing: false,
                };
                let c = Composer {
                    send: Some(send),
                    ..c
                };
                m.uploads.composers.insert(key.clone(), c);
                true
            }
            None => false,
        }
    };
    ctx.model
        .lock()
        .unwrap()
        .uploads
        .end_opening(Some(id.clone()));
    open_recorded(ctx, id.clone());
    ctx.publish();
    if files {
        advance(ctx, &key);
    } else {
        send_outgoing(ctx, id, None, out, false);
    }
}
