//! Sending a recording as a file of a message, and what core says came of it. The files go only
//! on an `Ok`.

use super::super::{Pane, State};
use super::pane_of;
use rune::Tx;
use slack_core::record::{RecordEvent, ScreenFlags};
use slack_core::{Command, Doc, RecordingOutcome};

impl State {
    /// The finished recording of `composer`, which Send takes along.
    pub(in crate::ui) fn ready_recording(&self, composer: &str) -> Option<String> {
        let view = self.recording_view(composer)?;
        view.phase.ready().then_some(view.id)
    }

    /// Sends recording `id` of `composer` with `doc` and the files attached there.
    pub(in crate::ui) fn send_recording(
        &mut self,
        (pane, composer, id): (Pane, String, String),
        doc: Doc,
        broadcast: bool,
        tx: &mut Tx,
    ) {
        self.free_recording(|_, playing| playing == id);
        // A file that is not there is core's to report.
        let path = self.recording_file(&id).unwrap_or_default();
        if broadcast {
            self.recordings.broadcast.insert(id.clone());
        } else {
            self.recordings.broadcast.remove(&id);
        }
        let target = self.record_target(&composer);
        self.record_step(&target, &id, RecordEvent::Send, tx);
        self.command(Command::SendRecording {
            id,
            key: composer,
            path,
            doc,
            broadcast,
        });
        self.focus_composer(pane);
    }

    /// Retry: Send again, to the channel too if the failed send was.
    pub(in crate::ui) fn resend_recording(&mut self, pane: Pane, id: &str, tx: &mut Tx) {
        if pane == Pane::Thread && self.recordings.broadcast.contains(id) {
            self.conv_ui_mut(pane).thread_broadcast = true;
        }
        self.submit(pane, tx);
    }

    /// The core of `team` goes: it answers for no send any more.
    pub(in crate::ui) fn release_sends(&mut self, team: &str) {
        self.recordings.records.release_sends(team);
    }

    /// Takes what each workspace's core says of its sends, once each. True when one landed.
    pub(in crate::ui) fn take_recording_outcomes(&mut self, tx: &mut Tx) -> bool {
        let shown = self.active;
        let mut moved = false;
        let mut failed = Vec::new();
        for i in 0..self.workspaces.len() {
            let w = &self.workspaces[i];
            let new: Vec<RecordingOutcome> = (w.ui.view.recordings_sent.iter())
                .filter(|o| o.seq > w.ui.recording_seen)
                .cloned()
                .collect();
            let records = &self.recordings.records;
            failed.extend(new.iter().filter_map(|o| {
                let target = records.target_of(&o.id)?.clone();
                Some((target, o.result.clone().err()?))
            }));
            if let Some(last) = new.iter().map(|o| o.seq).max() {
                self.at(i, |s| {
                    for outcome in new {
                        s.take_outcome(outcome, i == shown, tx);
                    }
                    s.recording_seen = last;
                });
                self.workspaces[i].core.recordings_seen(last);
                moved = true;
            }
            // A core that is signed out answers no more.
            let view = &self.workspaces[i].ui.view;
            if !view.status.signed_in() {
                let team = view.team_id.clone();
                self.release_sends(&team);
            }
        }
        for (target, why) in failed {
            // On screen the card says it.
            if !self.recorder_shown(&target, ScreenFlags::default()) {
                self.toast_failed_send(target, &why);
            }
        }
        if moved {
            tx.animated();
        }
        moved
    }

    /// One outcome of the active workspace, which is on screen when `shown`.
    fn take_outcome(&mut self, outcome: RecordingOutcome, shown: bool, tx: &mut Tx) {
        let RecordingOutcome {
            id,
            key,
            result,
            text,
            ..
        } = outcome;
        let target = self.record_target(&key);
        let in_front = shown
            && self
                .pane_info(pane_of(&target))
                .is_some_and(|p| p.id == key.as_str());
        let held = in_front && self.card_focused(&target, tx);
        let before = self.phase_of(&target);
        match result {
            Ok(()) => {
                // It may show as a preview again (the workspace looked signed out).
                self.record_event(&id, RecordEvent::Send, tx);
                self.record_event(&id, RecordEvent::Sent, tx);
            }
            Err(why) => self.record_event(&id, RecordEvent::SendFailed(why), tx),
        }
        if held {
            self.follow_focus(&target, before, held, tx);
        }
        if let Some(doc) = text {
            let view = self.view.clone();
            self.merge_back(&key, &doc, &view);
        }
    }
}
