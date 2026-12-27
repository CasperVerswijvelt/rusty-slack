//! The New message pane's Send: it waits for the conversation to open, then the pane's files
//! move there and go as any composer's do (`uploads.rs`).

use super::Ctx;
use super::attach::too_many_files;
use super::outgoing::send_local;
use super::recording::NO_CONVERSATION;
use super::serve::open_recorded_now;
use super::uploads::advance;
use crate::compose::Outgoing;
use crate::drafts::{self, composer_key};
use crate::outbox::Held;
use crate::source::SlackSource;
use crate::unsent;
use crate::uploads::{Composer, MAX_FILES, NEW_MESSAGE_KEY, SendJob, Uploads};
use std::sync::Arc;

/// Marks the New message pane's Send as waiting for its conversation; false while one does.
pub(super) fn start_opening<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>) -> bool {
    let mut m = ctx.model.lock().unwrap();
    !std::mem::replace(&mut m.uploads.opening, true)
}

/// The New message pane's Send did not open a conversation: it all stays in the pane.
/// `keep`: its stored copy stays too.
pub(super) fn open_failed<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, keep: bool) {
    if !keep {
        unsent::drop_new_message(ctx);
    }
    ctx.model.lock().unwrap().uploads.end_opening(None, false);
    ctx.publish();
}

/// What becomes of the pane's Send once its conversation is there.
enum Delivery {
    /// No files: the text goes at once.
    Text,
    /// The files moved to the conversation's empty composer and go from there.
    Files,
    /// Files waited there: the new ones and the text joined them, nothing sent.
    HandedOver,
    /// That composer can't take them: it all stays in the pane.
    Refused(String),
}

/// Conversation `id` is there for the New message pane's Send: its files move to `id`'s
/// composer and go from there, so a failure ends as in any channel. A composer that already
/// holds files would post them along: then files and text wait there for the user's Send.
pub(super) fn deliver<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, id: String, out: Outgoing) {
    let key = composer_key(&id, None);
    let delivery = {
        let mut m = ctx.model.lock().unwrap();
        let delivery = match m.refuses_sends(&id) {
            true => Delivery::Refused(NO_CONVERSATION.into()),
            false => m.uploads.move_pane(&key, &id, &out),
        };
        // In one lock with the text handed over: the view that ends the Send holds it.
        let refused = matches!(delivery, Delivery::Refused(_));
        m.uploads
            .end_opening((!refused).then(|| id.clone()), refused);
        delivery
    };
    if let Delivery::Refused(why) = delivery {
        unsent::drop_new_message(ctx);
        return ctx.toast(why, None);
    }
    // The text handed over is in that draft before any view carries it.
    if matches!(delivery, Delivery::HandedOver) {
        let text = out.typed();
        if !text.trim().is_empty()
            && let Err(e) = drafts::take_over(ctx, &key, &text, true)
        {
            return ctx.fail(e.into());
        }
    }
    unsent::keep_gifs(ctx, NEW_MESSAGE_KEY);
    unsent::keep_gifs(ctx, &key);
    // The view that ends the Send has the conversation selected.
    if !open_recorded_now(ctx, id.clone()) {
        ctx.publish();
    }
    // The stored copy goes in the write that puts the text in the outbox or the draft; this
    // takes the rest of it, when there was no text.
    match delivery {
        Delivery::Files => {
            crate::outbox::keep_files(ctx, &key, true);
            // Without a text they are not in the outbox.
            unsent::files::keep(ctx, &[NEW_MESSAGE_KEY, &key], None);
            unsent::drop_new_message(ctx);
            advance(ctx, &key)
        }
        Delivery::HandedOver => {
            unsent::files::keep(ctx, &[NEW_MESSAGE_KEY, &key], None);
            unsent::drop_new_message(ctx);
            ctx.toast("Check the files waiting here, then send.", None)
        }
        // The conversation's own draft was not typed in the pane: it stays.
        Delivery::Text => {
            send_local(ctx, id, None, out, false, Held::NewMessage, Vec::new());
            unsent::drop_new_message(ctx);
        }
        Delivery::Refused(_) => {}
    }
}

/// [`super::Command::LeaveNewMessage`]. Files that cannot join there stay in the pane.
pub(super) fn left<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, to: &str) {
    let key = composer_key(to, None);
    let why = {
        let mut m = ctx.model.lock().unwrap();
        // They are of the Send that waits.
        if m.uploads.opening {
            return;
        }
        let closed = m.refuses_sends(to).then(|| NO_CONVERSATION.to_string());
        let why = closed.or_else(|| m.uploads.pane_unfit(&key));
        match (why, m.uploads.composers.remove(NEW_MESSAGE_KEY)) {
            (_, None) => None,
            (Some(why), Some(pane)) => {
                m.uploads.composers.insert(NEW_MESSAGE_KEY.into(), pane);
                Some(why)
            }
            (None, Some(pane)) => {
                let there = m.uploads.composers.entry(key.clone()).or_default();
                there.files.extend(pane.files);
                None
            }
        }
    };
    unsent::files::keep(ctx, &[NEW_MESSAGE_KEY, &key], None);
    unsent::drop_new_message(ctx);
    match why {
        Some(why) => ctx.toast(format!("{why} The files are still in New message."), None),
        None => ctx.publish(),
    }
}

impl Uploads {
    /// Why composer `key` cannot take the pane's files now.
    pub(super) fn pane_unfit(&self, key: &str) -> Option<String> {
        let pane = self.composers.get(NEW_MESSAGE_KEY)?;
        let there = self.composers.get(key)?;
        if there.send.is_some() {
            Some("That conversation is still sending. Try again in a moment.".into())
        } else if !there.gifs.is_empty() {
            Some("That conversation has a GIF waiting. Send or remove it first.".into())
        } else if there.files.len() + pane.files.len() > MAX_FILES {
            Some(too_many_files())
        } else {
            None
        }
    }

    /// Moves the pane's files to composer `key` of conversation `id`, under the limits of an
    /// attach ([`MAX_FILES`]; each file's size was checked when it was attached).
    fn move_pane(&mut self, key: &str, id: &str, out: &Outgoing) -> Delivery {
        if let Some(why) = self.pane_unfit(key) {
            return Delivery::Refused(why);
        }
        let Some(pane) = self.composers.remove(NEW_MESSAGE_KEY) else {
            return Delivery::Text;
        };
        let Some(there) = self.composers.get_mut(key) else {
            let send = SendJob {
                channel: id.to_string(),
                thread_ts: None,
                broadcast: false,
                out: out.clone(),
                draft: None,
                stored: None,
                unkept: false,
                completing: false,
                posting: Vec::new(),
                recording: None,
            };
            let send = Some(send);
            self.composers
                .insert(key.to_string(), Composer { send, ..pane });
            return Delivery::Files;
        };
        there.files.extend(pane.files);
        if out.wire_text(&Default::default()).is_some() {
            self.restore(key, out.clone());
        }
        Delivery::HandedOver
    }
}
