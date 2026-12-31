//! A core with no session: what it still does with the commands the app sends.

use super::recording::refuse_signed_out;
use super::{Command, FlushTicket, Shared, WindowCommand};
use crate::compose::Outgoing;
use crate::drafts::composer_key;
use crate::drafts_view::DraftsCommand;
use crate::media::{ClipKey, ClipLoad, ClipLoadState, next_seq};
use crate::model::Model;
use crate::on_view::Prefs;
use crate::saved_drafts::SavedDraftCommand;
use crate::uploads::NEW_MESSAGE_KEY;
use crate::{FilesCommand, LeftOutCommand, unsent};
use slack_store::Store;
use std::sync::atomic::Ordering;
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
/// flush has nothing left to wait for. A message goes back to its box, and the files waiting
/// there change, in `m`: a cache's model.
pub(super) fn wait_without_session(
    rx: &mut UnboundedReceiver<Command>,
    shared: &Shared,
    retry: bool,
    mut store: Option<&mut Store>,
    m: &mut Model,
    prefs: &mut Prefs,
) -> Waited {
    loop {
        let cmd = rx.blocking_recv().map(|cmd| match cmd {
            Command::Window(WindowCommand::In(_, cmd)) => *cmd,
            cmd => cmd,
        });
        match cmd {
            Some(Command::Refresh) if retry => return Waited::Retry,
            Some(Command::SignOut) => return Waited::SignOut,
            // The cached rows show: a clip pressed there must not wait for ever.
            Some(Command::LoadClip(key)) => refuse_clip(shared, key),
            Some(cmd @ Command::SendRecording { .. }) => {
                write(shared, store.as_deref_mut(), m);
                if let Command::SendRecording { key, doc, .. } = &cmd {
                    shared.unsaved.taken(key, &doc.to_draft());
                }
                refuse_signed_out(shared, cmd)
            }
            // Kept for the next start: nothing opens a conversation here.
            Some(Command::OpenDmAndSendDoc { .. } | Command::KeepNewMessage { .. }) => {
                write(shared, store.as_deref_mut(), m)
            }
            Some(Command::DiscardPending { key }) => {
                if key == NEW_MESSAGE_KEY {
                    let _disk = shared.unsaved.lock_disk();
                    shared.unsaved.forget_new_message();
                    if let Some(store) = store.as_deref() {
                        unsent::delete_new_message(store);
                    }
                    m.kept_new_message = None;
                }
                m.uploads.composers.remove(&key);
                files_changed(shared, store.as_deref(), m, &key);
            }
            Some(Command::RemovePending { key, local_id }) => {
                if m.uploads.take_out(&key, local_id).is_some() {
                    files_changed(shared, store.as_deref(), m, &key);
                }
            }
            Some(Command::Files(FilesCommand::EditPending {
                local_id,
                title,
                description,
            })) => {
                // Nothing uploads here. The dialog refuses what does not fit.
                let edited = m.uploads.edit(local_id, &title, &description, None);
                if let Ok(Some(edited)) = edited {
                    files_changed(shared, store.as_deref(), m, &edited.key);
                }
            }
            Some(Command::Files(FilesCommand::MovePending {
                local_id,
                anchor,
                side,
            })) => {
                if let Some(key) = m.uploads.shift(local_id, anchor, side) {
                    files_changed(shared, store.as_deref(), m, &key);
                }
            }
            Some(Command::Files(FilesCommand::NewMessageShown)) => m.uploads.pane_shown = true,
            Some(Command::Files(FilesCommand::WindowOpened)) => prefs.no_window = false,
            Some(Command::Send {
                channel,
                thread_ts,
                text,
                ..
            }) => give_back(
                shared,
                store.as_deref_mut(),
                m,
                &channel,
                thread_ts.as_deref(),
                Outgoing::Text(text),
            ),
            Some(Command::SendDoc {
                conversation,
                thread,
                doc,
                ..
            }) => give_back(
                shared,
                store.as_deref_mut(),
                m,
                &conversation,
                thread.as_deref(),
                Outgoing::Doc(doc),
            ),
            // No session to swap with: the box gets its text back.
            Some(Command::Drafts(DraftsCommand::Saved(SavedDraftCommand::Swap {
                key,
                text,
                open,
            }))) => {
                write(shared, store.as_deref_mut(), m);
                m.saved.revert(&key, open, &text);
                shared.republish(|v| v.draft_reverts = m.saved.reverts.list());
            }
            Some(Command::SaveDraft { key, .. }) => {
                shared.unsaved.handled(&key);
                write(shared, store.as_deref_mut(), m);
            }
            Some(Command::FlushDrafts(FlushTicket { ticket, .. })) => {
                write(shared, store.as_deref_mut(), m);
                let left = store.as_deref().map_or(0, |s| shared.refused_texts(|| s));
                shared.unwritten.store(left, Ordering::SeqCst);
                shared.flushed(ticket);
            }
            Some(Command::SetChoices(c)) => prefs.choices = c,
            Some(Command::SetDisplay(d)) => prefs.display = d,
            Some(Command::LeftOut(LeftOutCommand::Channels(ids))) => {
                m.search_excluded.set(ids);
            }
            Some(_) => {}
            None => return Waited::Gone,
        }
    }
}

/// Writes the drafts and messages not on disk, and what the file refused before.
fn write(shared: &Shared, store: Option<&mut Store>, m: &mut Model) {
    if let Some(store) = store {
        let _disk = shared.unsaved.lock_disk();
        shared.unsaved.write_or_repair(store, m);
        let _ = store.write_waiting();
    }
}

fn give_back(
    shared: &Shared,
    store: Option<&mut Store>,
    m: &mut Model,
    channel: &str,
    thread: Option<&str>,
    out: Outgoing,
) {
    write(shared, store, m);
    let key = composer_key(channel, thread);
    shared.unsaved.taken(&key, &out.typed());
    m.uploads.restore(&key, out);
    shared.republish(|v| v.composer_restores = m.uploads.restores.list());
}

/// What waits in composer `key` changed: kept for the next start, and shown.
fn files_changed(shared: &Shared, store: Option<&Store>, m: &mut Model, key: &str) {
    if let Some(store) = store {
        let _disk = shared.unsaved.lock_disk();
        unsent::write_gifs(m, store, key);
        unsent::files::write(m, store, &[key], None);
    }
    shared.republish(|v| {
        v.pending_files = m.uploads.view();
        v.new_message_kept = m.kept_new_message.clone();
    });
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::media::MediaOptions;
    use crate::sync::{Core, ViewState};

    /// A list of files the disk refused is written with the next draft, or at quit.
    #[test]
    fn a_refused_list_of_files_is_written_later() {
        let (core, _rx) = Core::new(ViewState::default(), MediaOptions::default(), || {});
        let mut store = Store::open_in_memory().unwrap();
        store.read_only(true);
        store.set_unsent("files:C1", Some("list")).unwrap_err();
        store.read_only(false);
        write(&core.shared, Some(&mut store), &mut Model::default());
        let rows = store.unsent().unwrap();
        assert_eq!(rows, [("files:C1".into(), "list".into())]);
    }
}
