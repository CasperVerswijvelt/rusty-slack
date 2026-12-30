//! The recordings on disk: read back at launch, named once, and deleted. A file goes only here
//! or with a start that was cancelled (`Device::cancel`), and only when core says so or the
//! user signs out.

use super::super::State;
use super::super::motion::Motion;
use rune::{LiveRegion, Tx};
use slack_core::record::{RecordTarget, RecordingStore, Restored, SignOutNote, send_failed_toast};
use slack_core::{Command, ViewState, split_composer_key};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};

/// Where the restore puts what it found.
pub(super) type Restoring = Arc<Mutex<Option<Restored>>>;

/// Reads the recordings of `dir` on a thread of its own, after `before` there, then calls `wake`.
pub(super) fn restore(
    dir: PathBuf,
    before: impl FnOnce() + Send + 'static,
    wake: impl FnOnce() + Send + 'static,
) -> Restoring {
    let slot = Restoring::default();
    let out = slot.clone();
    let read = move || {
        before();
        let found = RecordingStore::new(dir).restore();
        *out.lock().unwrap_or_else(PoisonError::into_inner) = Some(found);
        wake();
    };
    let named = std::thread::Builder::new().name("recordings".into());
    if named.spawn(read).is_err() {
        let unread = Restored {
            unread: true,
            ..Restored::default()
        };
        *slot.lock().unwrap_or_else(PoisonError::into_inner) = Some(unread);
    }
    slot
}

impl State {
    /// The recordings of earlier runs are read, or there is nothing to read.
    pub fn recordings_restored(&self) -> bool {
        let kit = self.recordings.kit.as_ref();
        kit.is_none_or(|k| k.restoring.is_none())
    }

    /// Takes what the restore found, once it is done. True when it was just taken.
    pub(in crate::ui) fn take_restored(&mut self) -> bool {
        let Some(kit) = &mut self.recordings.kit else {
            return false;
        };
        let found = kit.restoring.as_ref().and_then(|slot| {
            let mut slot = slot.lock().unwrap_or_else(PoisonError::into_inner);
            slot.take()
        });
        let Some(mut found) = found else {
            return false;
        };
        kit.restoring = None;
        // A sign-out may have deleted some since they were read.
        found.entries.retain(|e| kit.store.holds(&e.id));
        self.recordings.records.restore_all(found);
        true
    }

    /// Shows and speaks the launch message, when there is one and a window to show it.
    pub(super) fn say_kept(&mut self, tx: &mut Tx) {
        if let Some(text) = self.recordings.say.take() {
            tx.announce(text, LiveRegion::Polite);
        }
        if !tx.window_visible() {
            return;
        }
        let Some(active) = self.workspaces.get(self.active) else {
            return;
        };
        let views: Vec<&ViewState> = self.workspaces.iter().map(|w| &*w.ui.view).collect();
        let records = &mut self.recordings.records;
        if let Some((text, toast)) = records.take_launch_message(&active.ui.view, &views) {
            tx.announce(text, LiveRegion::Polite);
            self.command(toast);
        }
    }

    /// The send of the recording of `target` failed with `why`, already announced, while its
    /// card is not on screen.
    pub(super) fn toast_failed_send(&mut self, target: RecordTarget, why: &str) {
        let views: Vec<&ViewState> = self.workspaces.iter().map(|w| &*w.ui.view).collect();
        let toast = send_failed_toast(&views, target, why);
        self.command(toast);
    }

    /// The toast's "Open": the composer of `target`, in its workspace.
    pub(in crate::ui) fn open_recording(&mut self, target: &RecordTarget) {
        if !self.in_main() {
            let target = target.clone();
            return self.hand_to_main(move |s, _| s.open_recording(&target));
        }
        let (_, thread) = split_composer_key(&target.composer);
        self.notification_clicked_in(&target.team, target.channel(), thread);
    }

    /// This press is the second click of a double click on a card. The bin must not take it: the
    /// first one, on Stop or on the bin of the recording before, put it under the pointer.
    pub(super) fn second_click(&mut self, tx: &Tx) -> bool {
        // 0: a key.
        if tx.press_clicks() == 0 {
            return false;
        }
        let now = tx.clock();
        let before = self.recordings.clicked.replace(now);
        before.is_some_and(|at| now - at < Motion::DOUBLE_CLICK.as_secs_f64())
    }

    fn tell(&mut self, text: &str, tx: &mut Tx) {
        self.command(Command::ShowToast { text: text.into() });
        tx.announce(text, LiveRegion::Polite);
    }

    /// Deletes the files of recording `id`. False when its sound is still there: the recording
    /// is back in its composer then, with its bin.
    fn delete_files(&mut self, id: &str) -> bool {
        // Its player goes before its file.
        self.drop_poster(id);
        let Some(kit) = &self.recordings.kit else {
            return true;
        };
        // A sidecar left alone goes at the next restore.
        if kit.store.delete(id).is_ok() || !kit.store.holds(id) {
            return true;
        }
        if let Some(entry) = kit.store.entry(id) {
            self.recordings.records.restore(entry);
        }
        false
    }

    /// Core is done with recording `id`. `failed` is what to say when it cannot be deleted; a
    /// start that never got anywhere has nothing to say.
    pub(super) fn delete_recording(&mut self, id: &str, failed: Option<&str>, tx: &mut Tx) {
        if !self.delete_files(id)
            && let Some(text) = failed
        {
            self.tell(text, tx);
        }
    }

    /// The sign-out confirm of `team` opens: looks whether there is anything to lose.
    pub(in crate::ui) fn sign_out_asked(&mut self, team: &str) {
        let kit = self.recordings.kit.as_ref();
        self.recordings.sign_out = if kit.is_some_and(|k| k.store.has_team(team)) {
            SignOutNote::Deletes
        } else {
            SignOutNote::None
        };
    }

    pub(in crate::ui) fn sign_out_note(&self) -> SignOutNote {
        self.recordings.sign_out
    }

    /// The user signs out of `team`: its capture ends and its recordings go. False when some
    /// could not be deleted and the user has not heard yet: the confirm now says so.
    pub(in crate::ui) fn forget_recordings(&mut self, team: &str) -> bool {
        self.free_recording(|of, _| of == team);
        let gone = self.recordings.records.sign_out(team);
        self.cancel_capture(|c| c.target.team == team, false);
        let mut done = true;
        for (id, _) in gone {
            done &= self.delete_files(&id);
        }
        // What was never restored: still being read, or unreadable then.
        if let Some(kit) = &self.recordings.kit {
            done &= kit.store.delete_team(team).is_ok();
        }
        if done || self.recordings.sign_out == SignOutNote::Failed {
            return true;
        }
        self.recordings.sign_out = SignOutNote::Failed;
        self.recordings.say = Some(SignOutNote::Failed.text());
        false
    }
}
