//! A core with no session: what it still does with the commands the app sends.

use super::recording::refuse_signed_out;
use super::{Command, FlushTicket, Shared};
use crate::compose::Outgoing;
use crate::drafts::composer_key;
use crate::media::{ClipKey, ClipLoad, ClipLoadState, next_seq};
use crate::on_view::Prefs;
use crate::uploads::{NEW_MESSAGE_KEY, Uploads};
use slack_store::Store;
use tokio::sync::mpsc::UnboundedReceiver;

/// What a core without a session got while it waited.
pub(super) enum Waited {
    /// "Try again": read the session again.
    Retry,
    SignOut,
    /// The [`Core`] was dropped.
    Gone,
}

/// Waits for a command a core without a session can act on: [`Command::SignOut`], and
/// [`Command::Refresh`] when `retry`. Drafts go into `store` (the team's cache) at once, so a
/// flush has nothing left to wait for. A message goes back to its box through `uploads`.
pub(super) fn wait_without_session(
    rx: &mut UnboundedReceiver<Command>,
    shared: &Shared,
    retry: bool,
    store: Option<&Store>,
    uploads: &mut Uploads,
    prefs: &mut Prefs,
) -> Waited {
    let write = || {
        if let Some(store) = store {
            let _disk = shared.unsaved.lock_disk();
            shared.unsaved.write_into(store);
        }
    };
    let unsent = |uploads: &mut Uploads, channel: &str, thread: Option<&str>, out: Outgoing| {
        write();
        let key = composer_key(channel, thread);
        shared.unsaved.taken(&key, &out.typed());
        uploads.restore(&key, out);
        shared.republish(|v| v.composer_restores = uploads.restores.list());
    };
    loop {
        match rx.blocking_recv() {
            Some(Command::Refresh) if retry => return Waited::Retry,
            Some(Command::SignOut) => return Waited::SignOut,
            // The cached rows show: a clip pressed there must not wait for ever.
            Some(Command::LoadClip(key)) => refuse_clip(shared, key),
            Some(cmd @ Command::SendRecording { .. }) => {
                write();
                if let Command::SendRecording { key, doc, .. } = &cmd {
                    shared.unsaved.taken(key, &doc.to_draft());
                }
                refuse_signed_out(shared, cmd)
            }
            // Kept for the next start: nothing opens a conversation here.
            Some(Command::OpenDmAndSendDoc { .. } | Command::KeepNewMessage { .. }) => write(),
            Some(Command::DiscardPending { key }) if key == NEW_MESSAGE_KEY => {
                if let Some(store) = store {
                    let _disk = shared.unsaved.lock_disk();
                    shared.unsaved.forget_new_message();
                    crate::unsent::delete_new_message(store);
                    let files = crate::unsent::files::name(NEW_MESSAGE_KEY);
                    let _ = store.set_unsent(&files, None);
                }
                uploads.composers.remove(NEW_MESSAGE_KEY);
            }
            Some(Command::Send {
                channel,
                thread_ts,
                text,
                ..
            }) => unsent(
                uploads,
                &channel,
                thread_ts.as_deref(),
                Outgoing::Text(text),
            ),
            Some(Command::SendDoc {
                conversation,
                thread,
                doc,
                ..
            }) => unsent(
                uploads,
                &conversation,
                thread.as_deref(),
                Outgoing::Doc(doc),
            ),
            Some(Command::SaveDraft { key, .. }) => {
                shared.unsaved.handled(&key);
                write();
            }
            Some(Command::FlushDrafts(FlushTicket(t))) => {
                write();
                shared.flushed(t);
            }
            Some(Command::SetChoices(c)) => prefs.choices = c,
            Some(Command::SetDisplay(d)) => prefs.display = d,
            Some(_) => {}
            None => return Waited::Gone,
        }
    }
}

/// Publishes the shown view again with `key`'s load failed.
fn refuse_clip(shared: &Shared, key: ClipKey) {
    shared.republish(|view| {
        view.clip_load = Some(ClipLoad {
            key,
            state: ClipLoadState::Failed,
            seq: next_seq(),
        });
    });
}
