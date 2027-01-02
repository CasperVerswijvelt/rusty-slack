//! Recording voice and video clips: the state machine. The app holds the device, feeds what
//! happens in as [`RecordEvent`]s and carries out the [`RecordEffect`]s.

mod marker;
mod notice;
mod store;
mod view;

pub use marker::{Marker, composer_marker};
pub use notice::{NOT_DELETED, SENT_NOT_DELETED, SignOutNote, send_failed_toast};
pub(crate) use store::recorded_at;
pub use store::{Entry, RecordingStore, Restored, new_id};
pub use view::{
    CaptureState, Card, CardButton, DISMISS_LABEL, RECORD_AUDIO_LABEL, RECORD_VIDEO_LABEL,
    RecordView, STOP_LABEL, ScreenFlags, UNSUPPORTED_HELP, VIDEO_HELP, capture_event, card,
    enough_space, recorder_shown, video_available, video_supported, voice_ext,
};

use crate::drafts_view::UnsentRecording;
use serde::{Deserialize, Serialize};

/// A recording stops at this length.
pub const MAX_RECORD_SECONDS: f64 = 300.0;

/// Whether video clips can be recorded on real accounts. Off until recording was checked on a
/// real camera. The demo ignores it. Ask [`video_available`].
pub const VIDEO_CLIPS_AVAILABLE: bool = false;

/// A camera that ends the file itself at the limit may write a little less than it.
const NEAR_LIMIT: f64 = MAX_RECORD_SECONDS - 0.5;

const LIMIT_NOTE: &str = "Reached the 5 minute limit";
const INTERRUPTED_NOTE: &str = "The microphone changed, so recording stopped";
const UNFOCUSED_NOTE: &str = "You left the window, so recording stopped";
/// A camera, a microphone or a full disk can end a video.
const STOPPED_EARLY_NOTE: &str = "Recording stopped early. What was recorded is kept.";
const SAVE_FAILED_NOTE: &str = "Couldn't save the recording properly. It is kept.";
const LOST_NOTE: &str = "Couldn't save the recording.";
const MAYBE_SENT_NOTE: &str =
    "This may have been sent already. Check the conversation before you send it again.";

/// What is recorded.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum RecordKind {
    Voice,
    Video,
}

/// The composer a recording belongs to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordTarget {
    pub team: String,
    /// [`crate::composer_key`].
    pub composer: String,
}

impl RecordTarget {
    /// The composer's conversation.
    pub fn channel(&self) -> &str {
        self.composer.split(':').next().unwrap_or_default()
    }
}

/// Why there is no recording.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fault {
    Denied(RecordKind),
    Restricted(RecordKind),
    NoDevice(RecordKind),
    StartFailed(RecordKind),
    DiskFull,
    /// Windows has no Media Foundation or no AAC encoder (an N edition).
    NoEncoder,
    /// Linux has neither libpulse nor ALSA.
    Unsupported,
}

impl Fault {
    /// The device it is about: a video may lack its microphone.
    pub fn kind(self) -> Option<RecordKind> {
        match self {
            Fault::Denied(k)
            | Fault::Restricted(k)
            | Fault::NoDevice(k)
            | Fault::StartFailed(k) => Some(k),
            Fault::DiskFull | Fault::NoEncoder | Fault::Unsupported => None,
        }
    }
}

/// Where a recording is.
#[derive(Debug, Clone, PartialEq)]
pub enum RecordPhase {
    /// Waiting for permission or for the device.
    Asking,
    Recording,
    /// The device was told to stop; [`RecordEvent::Finished`] ends it.
    Finishing,
    Preview,
    Sending,
    /// The send failed, with why.
    Failed(String),
    Refused(Fault),
}

impl RecordPhase {
    /// Finished and still here: it plays and can be sent.
    pub fn ready(&self) -> bool {
        matches!(self, RecordPhase::Preview | RecordPhase::Failed(_))
    }
}

/// What happened to a recording.
#[derive(Debug, Clone, PartialEq)]
pub enum RecordEvent {
    /// Permission is there; the device starts.
    Granted,
    /// The device captures now.
    Started,
    /// The input level, 0 to 1, once per tick.
    Level(f32),
    /// Seconds recorded so far.
    Elapsed(f64),
    /// The user stops; while asking it cancels.
    Stop,
    /// The bin.
    Discard,
    /// Permission or the device said no.
    Refused(Fault),
    /// The message box is no longer shown ([`recorder_shown`]).
    Hidden,
    /// The window of the recorder lost the focus, which on Linux stands for covered.
    Unfocused,
    /// The input went away; `duration` seconds were saved.
    Interrupted {
        duration: f64,
    },
    /// "Try again" after a failed start. A failed send goes again with [`RecordEvent::Send`].
    Retry,
    /// Closes a refusal card.
    Dismiss,
    /// The device stopped with the file written. A stop that returned an error is 0, which
    /// keeps the last elapsed time.
    Finished {
        duration: f64,
    },
    /// The stopped device or the sidecar returned an error: the file stays.
    SaveFailed,
    /// As [`RecordEvent::SaveFailed`], with no file left that holds anything.
    Lost,
    Send,
    Sent,
    SendFailed(String),
    /// The user signed out of the recording's workspace.
    SignedOutByUser,
}

/// What the app does after a [`Records::step`], in order.
#[derive(Debug, Clone, PartialEq)]
pub enum RecordEffect {
    /// Stop the device and keep the file.
    StopCapture,
    /// Stop the device and drop the take.
    CancelCapture,
    /// [`RecordingStore::delete`].
    DeleteFiles,
    /// Say it to the screen reader, politely.
    Announce(String),
}

struct Record {
    id: String,
    target: RecordTarget,
    kind: RecordKind,
    phase: RecordPhase,
    /// While asking: the answer was yes.
    granted: bool,
    elapsed: f64,
    levels: Vec<u8>,
    note: Option<String>,
}

impl Record {
    fn new(id: String, target: RecordTarget, kind: RecordKind, phase: RecordPhase) -> Self {
        Record {
            id,
            target,
            kind,
            phase,
            granted: false,
            elapsed: 0.0,
            levels: Vec::new(),
            note: None,
        }
    }

    /// Holds the device.
    fn capturing(&self) -> bool {
        use RecordPhase::*;
        matches!(self.phase, Asking | Recording | Finishing)
    }

    fn set_duration(&mut self, seconds: f64) {
        if seconds > 0.0 && seconds.is_finite() {
            self.elapsed = seconds;
        }
    }

    fn interrupted_note(&self) -> &'static str {
        match self.kind {
            RecordKind::Voice => INTERRUPTED_NOTE,
            RecordKind::Video => STOPPED_EARLY_NOTE,
        }
    }

    /// Shows `note` from now on, and says it.
    fn annotate(&mut self, note: String) -> RecordEffect {
        self.note = Some(note.clone());
        RecordEffect::Announce(note)
    }

    /// The effects of `event`, and whether the recording is gone.
    fn step(&mut self, event: RecordEvent) -> (Vec<RecordEffect>, bool) {
        use RecordEffect::*;
        use RecordEvent as E;
        use RecordPhase as P;
        let none = (Vec::new(), false);
        let announce = |text: &str| Announce(text.to_string());
        match (&self.phase, event) {
            (P::Asking | P::Recording | P::Finishing, E::SignedOutByUser | E::Discard)
            | (P::Asking, E::Stop | E::Hidden | E::Unfocused) => {
                (vec![CancelCapture, DeleteFiles], true)
            }
            (_, E::SignedOutByUser) | (P::Preview | P::Failed(_), E::Discard) => {
                (vec![DeleteFiles], true)
            }
            (P::Refused(_), E::Dismiss | E::Discard) => (Vec::new(), true),
            (P::Asking, E::Granted) => {
                self.granted = true;
                none
            }
            (P::Asking, E::Started) => {
                self.phase = P::Recording;
                (vec![announce("Recording started")], false)
            }
            (P::Asking, E::Refused(fault)) => {
                self.phase = P::Refused(fault);
                let title = card(std::env::consts::OS, fault).title;
                (vec![CancelCapture, DeleteFiles, Announce(title)], false)
            }
            (P::Recording, E::Level(level)) => {
                // The cast reads NaN as 0 and caps at 255.
                self.levels.push((level * 255.0).round() as u8);
                none
            }
            (P::Recording, E::Elapsed(seconds)) => {
                self.set_duration(seconds.min(MAX_RECORD_SECONDS));
                if seconds < MAX_RECORD_SECONDS {
                    return none;
                }
                self.phase = P::Finishing;
                (vec![StopCapture, self.annotate(LIMIT_NOTE.into())], false)
            }
            (P::Recording, E::Stop | E::Hidden) => {
                self.phase = P::Finishing;
                (vec![StopCapture, announce("Recording stopped")], false)
            }
            // No cover to see, so the card says what stopped it.
            (P::Recording, E::Unfocused) => {
                self.phase = P::Finishing;
                (
                    vec![StopCapture, self.annotate(UNFOCUSED_NOTE.into())],
                    false,
                )
            }
            // Something was captured: it is kept, whatever went wrong.
            (P::Recording, E::Refused(fault)) => {
                self.phase = P::Preview;
                (
                    vec![
                        StopCapture,
                        self.annotate(card(std::env::consts::OS, fault).title),
                    ],
                    false,
                )
            }
            (P::Finishing, E::Refused(_)) => {
                self.phase = P::Preview;
                none
            }
            (P::Asking | P::Recording, E::Interrupted { duration }) => {
                self.set_duration(duration);
                self.phase = P::Preview;
                let note = self.interrupted_note();
                (vec![StopCapture, self.annotate(note.into())], false)
            }
            (P::Finishing, E::Interrupted { duration }) => {
                self.set_duration(duration);
                self.phase = P::Preview;
                let note = self.interrupted_note();
                (vec![self.annotate(note.into())], false)
            }
            // Nobody asked: the camera ended the file at its own limit.
            (P::Recording, E::Finished { duration }) if duration >= NEAR_LIMIT => {
                self.set_duration(duration);
                self.phase = P::Preview;
                (vec![self.annotate(LIMIT_NOTE.into())], false)
            }
            (P::Recording | P::Finishing, E::Finished { duration }) => {
                self.set_duration(duration);
                self.phase = P::Preview;
                none
            }
            (P::Preview, E::SaveFailed) => (vec![self.annotate(SAVE_FAILED_NOTE.into())], false),
            (P::Preview, E::Lost) => (vec![self.annotate(LOST_NOTE.into())], false),
            (P::Preview | P::Failed(_), E::Send) => {
                self.phase = P::Sending;
                none
            }
            (P::Sending, E::Sent) => (vec![DeleteFiles, announce("Recording sent")], true),
            (P::Sending, E::SendFailed(why)) => {
                let said = format!("Couldn't send the recording: {why}");
                self.phase = P::Failed(why);
                (vec![Announce(said)], false)
            }
            _ => none,
        }
    }
}

/// Every recording of the app: at most one holds the device. A composer takes one at a time;
/// when a restore finds more, the next shows once the first is gone.
#[derive(Default)]
pub struct Records {
    /// Oldest first.
    list: Vec<Record>,
    /// Kept from an earlier run and not yet named in a launch message.
    unnamed: Vec<String>,
    /// The restore could not read everything, and the user has not heard yet.
    unread: bool,
}

impl Records {
    /// A new recording `id` of `target`, asking. False while another holds the device or
    /// `target` has one already; a refusal card is replaced.
    pub fn begin(&mut self, target: &RecordTarget, kind: RecordKind, id: String) -> bool {
        if !self.can_record(target, true, true) {
            return false;
        }
        self.list.retain(|r| r.target != *target);
        let record = Record::new(id, target.clone(), kind, RecordPhase::Asking);
        self.list.push(record);
        true
    }

    /// Feeds `event` to recording `id`; an unknown id does nothing. [`RecordEvent::Retry`]
    /// after a failed start asks again under a new id, which [`Records::active`] names.
    pub fn step(&mut self, id: &str, event: RecordEvent) -> Vec<RecordEffect> {
        let free = self.active().is_none();
        let Some(i) = self.list.iter().position(|r| r.id == id) else {
            return Vec::new();
        };
        let record = &mut self.list[i];
        if let (RecordPhase::Refused(Fault::StartFailed(_)), RecordEvent::Retry) =
            (&record.phase, &event)
        {
            if free {
                let target = record.target.clone();
                *record = Record::new(new_id(), target, record.kind, RecordPhase::Asking);
            }
            return Vec::new();
        }
        let (effects, gone) = record.step(event);
        if gone {
            self.list.remove(i);
        }
        effects
    }

    /// The recordings of `team` that were made and not sent, oldest first: not one still
    /// being made.
    pub fn unsent_of(&self, team: &str) -> Vec<UnsentRecording> {
        use RecordPhase as P;
        let of_team = self.list.iter().filter(|r| r.target.team == team);
        of_team
            .filter(|r| {
                matches!(
                    r.phase,
                    P::Finishing | P::Preview | P::Sending | P::Failed(_)
                )
            })
            .map(|r| UnsentRecording {
                key: r.target.composer.clone(),
                id: r.id.clone(),
                seconds: r.elapsed as u32,
                busy: matches!(r.phase, P::Finishing | P::Sending),
                label: {
                    let clip = match r.kind {
                        RecordKind::Voice => "Voice clip",
                        RecordKind::Video => "Video clip",
                    };
                    format!("{clip}, {}", crate::clip::time_label(r.elapsed))
                },
            })
            .collect()
    }

    /// The user signs out of `team`: each of its recordings goes, with what to do for it.
    pub fn sign_out(&mut self, team: &str) -> Vec<(String, Vec<RecordEffect>)> {
        let ids: Vec<String> = self
            .list
            .iter()
            .filter(|r| r.target.team == team)
            .map(|r| r.id.clone())
            .collect();
        ids.into_iter()
            .map(|id| {
                let effects = self.step(&id, RecordEvent::SignedOutByUser);
                (id, effects)
            })
            .collect()
    }

    /// What was kept from an earlier run, for [`Records::take_launch_message`] to name.
    pub fn restore_all(&mut self, found: Restored) {
        self.unread |= found.unread;
        for entry in found.entries {
            self.unnamed.push(entry.id.clone());
            self.restore(entry);
        }
    }

    /// A recording that is on disk, in preview.
    pub fn restore(&mut self, entry: Entry) {
        if self.list.iter().any(|r| r.id == entry.id) {
            return;
        }
        self.list
            .retain(|r| r.target != entry.target || !matches!(r.phase, RecordPhase::Refused(_)));
        let mut record = Record::new(entry.id, entry.target, entry.kind, RecordPhase::Preview);
        record.set_duration(entry.duration);
        record.levels = entry.levels;
        record.note = entry.send_started.then(|| MAYBE_SENT_NOTE.into());
        // Ids sort by age.
        let at = self.list.partition_point(|r| r.id < record.id);
        self.list.insert(at, record);
    }

    /// The recording that holds the device: (id, composer).
    pub fn active(&self) -> Option<(&str, &RecordTarget)> {
        let record = self.list.iter().find(|r| r.capturing())?;
        Some((&record.id, &record.target))
    }

    /// The composer of recording `id`; `None` once it is gone.
    pub fn target_of(&self, id: &str) -> Option<&RecordTarget> {
        let record = self.list.iter().find(|r| r.id == id)?;
        Some(&record.target)
    }

    /// Recording `id` still waits for its answer: only then may a late "yes" start the device.
    pub fn is_asking(&self, id: &str) -> bool {
        self.list
            .iter()
            .any(|r| r.id == id && r.phase == RecordPhase::Asking)
    }

    /// What [`RecordingStore::finish`] writes for `id`: its seconds and levels.
    pub fn saved(&self, id: &str) -> Option<(f64, &[u8])> {
        let record = self.list.iter().find(|r| r.id == id)?;
        Some((record.elapsed, &record.levels))
    }

    /// The composer's recording or refusal card, the oldest one first.
    fn of(&self, target: &RecordTarget) -> Option<&Record> {
        self.list.iter().find(|r| r.target == *target)
    }

    /// The composer's recording; a refusal card is none.
    fn open(&self, target: &RecordTarget) -> Option<&Record> {
        self.of(target)
            .filter(|r| !matches!(r.phase, RecordPhase::Refused(_)))
    }

    /// The record buttons of `target` work: recording is `supported` on this system, the
    /// restore is done, no device is held and the composer has no recording.
    pub fn can_record(&self, target: &RecordTarget, supported: bool, restored: bool) -> bool {
        supported && restored && self.active().is_none() && self.open(target).is_none()
    }

    /// Send and Enter go. Attached `files` decide when there are any, else the text; a
    /// finished recording needs neither, and one still recording or sending blocks both.
    pub fn can_send(&self, target: &RecordTarget, files: Option<bool>, has_text: bool) -> bool {
        match self.open(target).map(|r| &r.phase) {
            None => files.unwrap_or(has_text),
            Some(phase) => phase.ready() && files.unwrap_or(true),
        }
    }

    /// The core that was sending for `team` is gone and will not answer: its recordings show
    /// as previews again.
    pub fn release_sends(&mut self, team: &str) {
        let sending = |r: &&mut Record| r.target.team == team && r.phase == RecordPhase::Sending;
        for record in self.list.iter_mut().filter(sending) {
            record.phase = RecordPhase::Preview;
        }
    }

    /// Scheduling is off while a recording is open.
    pub fn can_schedule(&self, target: &RecordTarget, composer_can: bool) -> bool {
        composer_can && self.open(target).is_none()
    }
}

#[cfg(test)]
mod tests;
