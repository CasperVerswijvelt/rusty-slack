//! Recording: the devices behind it, the capture that runs and the poll that feeds core's state
//! machine (`slack_core::record`), which decides. The real devices are in `crate::microphone`.

use super::{Pane, State, motion::Motion};
use rune::{
    FakeMicrophone, Key, KeyEvent, LiveRegion, MicPermission, Mods, Recorder, RecorderState,
    Recording, Tx, WakeKey, Waker,
};
use slack_core::NEW_MESSAGE_KEY;
use slack_core::record::{
    CaptureState, Fault, RecordEffect, RecordEvent, RecordKind, RecordPhase, RecordTarget,
    RecordView, RecordingStore, Records, UNSUPPORTED_HELP, capture_event, new_id,
};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

const TICK: WakeKey = WakeKey::new(3);

/// A microphone recording into one file.
pub trait MicCapture {
    /// The extension of the file it really writes.
    fn file_ext(&self) -> &str;
    fn start(&self);
    /// Keeps the file.
    fn stop(&self) -> Result<Recording, String>;
    /// Deletes the file: never to keep a recording.
    fn cancel(&self);
    fn state(&self) -> RecorderState;
    /// Seconds.
    fn elapsed(&self) -> f64;
    /// The input level, 0 to 1.
    fn level(&self) -> f32;
    /// Hears a change of state.
    fn set_waker(&self, waker: Waker);
}

/// What recording asks of the system.
pub trait Devices {
    /// Never prompts.
    fn permission(&self, kind: RecordKind) -> MicPermission;
    /// Prompts; `done` may be called from any thread.
    fn request(&self, kind: RecordKind, done: Box<dyn FnOnce(MicPermission) + Send>);
    fn open_settings(&self, kind: RecordKind);
    /// A microphone for the file `path`; nothing is captured before [`MicCapture::start`].
    fn mic(&self, path: &Path) -> Box<dyn MicCapture>;
}

/// Devices for the demo and tests: a [`FakeMicrophone`], no prompt, nothing opened.
#[derive(Default)]
pub struct FakeDevices {
    mic: FakeMicrophone,
}

impl FakeDevices {
    pub fn new(mic: FakeMicrophone) -> Self {
        FakeDevices { mic }
    }
}

impl Devices for FakeDevices {
    fn permission(&self, _: RecordKind) -> MicPermission {
        MicPermission::Granted
    }

    fn request(&self, _: RecordKind, done: Box<dyn FnOnce(MicPermission) + Send>) {
        done(MicPermission::Granted);
    }

    fn open_settings(&self, _: RecordKind) {}

    fn mic(&self, path: &Path) -> Box<dyn MicCapture> {
        // A fake microphone writes a WAV whatever the path says.
        let recorder = Recorder::to_file(path).fake(self.mic.clone());
        Box::new(RecorderMic::new(recorder, "wav"))
    }
}

/// Rune's recorder, on a fake microphone or the real one.
pub(crate) struct RecorderMic {
    recorder: Recorder,
    ext: &'static str,
}

impl RecorderMic {
    /// `ext`: the extension of the file `recorder` really writes.
    pub(crate) fn new(recorder: Recorder, ext: &'static str) -> Self {
        RecorderMic { recorder, ext }
    }
}

impl MicCapture for RecorderMic {
    fn file_ext(&self) -> &str {
        self.ext
    }
    fn start(&self) {
        self.recorder.start();
    }
    fn stop(&self) -> Result<Recording, String> {
        self.recorder.stop()
    }
    fn cancel(&self) {
        self.recorder.cancel();
    }
    fn state(&self) -> RecorderState {
        self.recorder.state()
    }
    fn elapsed(&self) -> f64 {
        self.recorder.elapsed()
    }
    fn level(&self) -> f32 {
        self.recorder.level().meter()
    }
    fn set_waker(&self, waker: Waker) {
        self.recorder.set_waker(waker);
    }
}

/// Devices and where their recordings go.
struct Kit {
    devices: Box<dyn Devices>,
    dir: PathBuf,
    store: RecordingStore,
}

struct Capture {
    id: String,
    target: RecordTarget,
    mic: Box<dyn MicCapture>,
}

impl Drop for Capture {
    /// However a capture goes, its device stops and keeps the file. After a stop or a cancel
    /// this changes nothing.
    fn drop(&mut self) {
        let _ = self.mic.stop();
    }
}

type Answers = Arc<Mutex<Vec<(String, RecordTarget, MicPermission)>>>;

/// Every recording of the app, whichever workspace it is in.
#[derive(Default)]
pub(super) struct Recordings {
    records: Records,
    /// `None` while recording is off.
    kit: Option<Kit>,
    /// This system cannot record.
    unsupported: bool,
    /// The recording whose Stop takes the focus from the control that started it.
    follow: Option<String>,
    /// The one capture that runs.
    capture: Option<Capture>,
    /// Permission answers not yet taken.
    answers: Answers,
    /// When the next level and time are read.
    tick: Option<f64>,
}

fn capture_state(state: RecorderState) -> CaptureState {
    match state {
        RecorderState::Idle => CaptureState::Idle,
        RecorderState::Starting => CaptureState::Starting,
        RecorderState::Recording => CaptureState::Recording,
        RecorderState::Paused => CaptureState::Paused,
        RecorderState::Stopped => CaptureState::Stopped,
        RecorderState::Interrupted(why) => CaptureState::Interrupted(why),
        RecorderState::Failed(why) => CaptureState::Failed(why),
        _ => CaptureState::Failed("unknown recorder state".to_string()),
    }
}

/// Where recordings are kept: with the demo's other media, which go at quit, or in the app's
/// data folder. `None` without one: nothing is recorded that could not be kept.
fn recordings_dir(demo: bool, data_dir: Option<&Path>) -> Option<PathBuf> {
    let base = if demo {
        slack_core::demo_media_dir()
    } else {
        data_dir?.to_path_buf()
    };
    Some(base.join("recordings"))
}

fn pane_of(target: &RecordTarget) -> Pane {
    if target.composer.contains(':') {
        Pane::Thread
    } else {
        Pane::Channel
    }
}

impl State {
    /// Turns recording on, on `devices`, keeping files in `dir`.
    pub fn set_recording(&mut self, devices: Box<dyn Devices>, dir: PathBuf) {
        let store = RecordingStore::new(dir.clone());
        self.recordings.kit = Some(Kit {
            devices,
            dir,
            store,
        });
    }

    /// [`State::set_recording`] in this run's own folder.
    pub fn set_devices(&mut self, devices: Box<dyn Devices>) {
        if let Some(dir) = recordings_dir(self.demo, self.settings_dir.as_deref()) {
            self.set_recording(devices, dir);
        }
    }

    pub fn set_recording_supported(&mut self, supported: bool) {
        self.recordings.unsupported = !supported;
    }

    /// The help of a record button: its name, or why it is off.
    pub(super) fn record_help(&self, label: &'static str) -> &'static str {
        if self.recordings.unsupported {
            UNSUPPORTED_HELP
        } else {
            label
        }
    }

    fn record_target(&self, composer: &str) -> RecordTarget {
        RecordTarget {
            team: self.view_state().team_id.clone(),
            composer: composer.to_string(),
        }
    }

    pub(super) fn recording_view(&self, composer: &str) -> Option<RecordView> {
        self.recordings.records.view(&self.record_target(composer))
    }

    pub(super) fn can_record(&self, composer: &str) -> bool {
        let r = &self.recordings;
        let supported = r.kit.is_some() && !r.unsupported;
        // The New message pane records nothing: it has no conversation yet.
        composer != NEW_MESSAGE_KEY
            && r.records
                .can_record(&self.record_target(composer), supported, true)
    }

    /// Send and Enter of composer `id` go, where the composer alone says `composer_can`.
    pub(super) fn record_can_send(&self, composer: &str, composer_can: bool) -> bool {
        // A finished recording is not sent yet, so on its own it turns nothing on.
        composer_can
            && self
                .recordings
                .records
                .can_send(&self.record_target(composer), composer_can)
    }

    pub(super) fn record_can_schedule(&self, composer: &str, composer_can: bool) -> bool {
        self.recordings
            .records
            .can_schedule(&self.record_target(composer), composer_can)
    }

    /// A record button or menu item of `composer`; `opener` is its element key.
    pub(super) fn record_pressed(&mut self, composer: &str, opener: &str, tx: &mut Tx) {
        // Only a keyboard user's focus moves on to Stop.
        let follow = tx.by_keys() || tx.focus_within(opener);
        let id = self.start_recording(composer, tx);
        self.recordings.follow = id.filter(|_| follow);
    }

    /// Asks first, and starts only on a yes. The new recording's id.
    fn start_recording(&mut self, composer: &str, tx: &mut Tx) -> Option<String> {
        if !self.can_record(composer) {
            return None;
        }
        let target = self.record_target(composer);
        let id = new_id();
        let records = &mut self.recordings.records;
        if !records.begin(&target, RecordKind::Voice, id.clone()) {
            return None;
        }
        self.ask_permission(id.clone(), target, tx);
        Some(id)
    }

    /// Reads the device and the permission answers on the UI thread, from any thread and also
    /// while no window shows and no poll runs.
    fn record_wake(&self) -> impl Fn() + Clone + Send + Sync + 'static {
        let app = self.app.clone();
        move || {
            if let Some(app) = &app {
                app.update_if(|s, tx| s.record_poll(tx.clock(), tx));
            }
        }
    }

    fn ask_permission(&mut self, id: String, target: RecordTarget, tx: &mut Tx) {
        let Some(kit) = &self.recordings.kit else {
            return;
        };
        match kit.devices.permission(RecordKind::Voice) {
            MicPermission::Undetermined => {
                let (answers, wake) = (self.recordings.answers.clone(), self.record_wake());
                let done = move |answer| {
                    let mut answers = answers.lock().unwrap_or_else(PoisonError::into_inner);
                    answers.push((id, target, answer));
                    drop(answers);
                    wake();
                };
                kit.devices.request(RecordKind::Voice, Box::new(done));
            }
            answer => self.permission_answered(&id, &target, answer, tx),
        }
    }

    /// A control of `composer`'s card feeds `event` to recording `id`.
    pub(super) fn record_press(
        &mut self,
        composer: &str,
        id: &str,
        event: RecordEvent,
        tx: &mut Tx,
    ) {
        let target = self.record_target(composer);
        self.record_step(&target, id, event, tx);
    }

    fn record_step(&mut self, target: &RecordTarget, id: &str, event: RecordEvent, tx: &mut Tx) {
        let held = self.card_focused(target, tx);
        let before = self.phase_of(target);
        self.record_event(id, event, tx);
        self.follow_focus(target, before, held, tx);
    }

    /// "Try again": core begins under a new id, which asks as the button did.
    pub(super) fn retry_recording(&mut self, composer: &str, id: &str, tx: &mut Tx) {
        let target = self.record_target(composer);
        let held = self.card_focused(&target, tx);
        self.record_event(id, RecordEvent::Retry, tx);
        let view = self.recordings.records.view(&target);
        if let Some(view) = view.filter(|v| v.phase == RecordPhase::Asking) {
            self.recordings.follow = held.then(|| view.id.clone());
            self.ask_permission(view.id, target, tx);
        }
    }

    pub(super) fn open_record_settings(&self, kind: RecordKind) {
        if let Some(kit) = &self.recordings.kit {
            kit.devices.open_settings(kind);
        }
    }

    /// Esc stops the recording that runs, unless something open takes the key first. It never
    /// discards: a prompt still waiting is left alone.
    pub(super) fn esc_stops_recording(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
        if ev.key != Key::Escape
            || ev.mods != Mods::NONE
            || self.overlay_open()
            || self.ac_showing().is_some()
            || self.search_menu_open()
        {
            return false;
        }
        let Some((id, target)) = self.recordings.records.active() else {
            return false;
        };
        let (id, target) = (id.to_string(), target.clone());
        if self.phase_of(&target) != Some(RecordPhase::Recording) {
            return false;
        }
        self.record_step(&target, &id, RecordEvent::Stop, tx);
        true
    }

    fn phase_of(&self, target: &RecordTarget) -> Option<RecordPhase> {
        self.recordings.records.view(target).map(|v| v.phase)
    }

    fn card_focused(&self, target: &RecordTarget, tx: &Tx) -> bool {
        tx.focus_within(&format!("{}record-panel", pane_of(target).prefix()))
    }

    /// The card's controls replace each other: the focus they held moves on. `before` is the
    /// phase before the change, `held` whether the card had the focus then.
    fn follow_focus(
        &mut self,
        target: &RecordTarget,
        before: Option<RecordPhase>,
        held: bool,
        tx: &mut Tx,
    ) {
        use RecordPhase as P;
        let after = self.recordings.records.view(target);
        let pane = pane_of(target);
        let pre = pane.prefix();
        let ring = tx.focus_visible();
        match after.as_ref().map(|v| (&v.phase, &v.id)) {
            Some((P::Recording, id)) if self.recordings.follow.as_ref() == Some(id) => {
                self.recordings.follow = None;
                // A user who moved on while the prompt was up stays there.
                let openers = ["composer-mic", "composer-plus", "record-panel"];
                if tx.focused_path().is_none()
                    || openers
                        .iter()
                        .any(|k| tx.focus_within(&format!("{pre}{k}")))
                {
                    tx.focus_when_shown(format!("{pre}record-stop"), ring);
                }
            }
            // The card, not its bin: a second Enter on Stop must not discard.
            Some((P::Preview, _))
                if held && matches!(before, Some(P::Recording | P::Finishing)) =>
            {
                tx.focus_when_shown(format!("{pre}record-card"), ring);
            }
            None if held && before.is_some() => self.focus_composer(pane),
            _ => {}
        }
    }

    /// A yes that comes after the bin starts nothing.
    fn permission_answered(
        &mut self,
        id: &str,
        target: &RecordTarget,
        answer: MicPermission,
        tx: &mut Tx,
    ) {
        if !self.recordings.records.is_asking(id) {
            return;
        }
        let kind = RecordKind::Voice;
        let fault = match answer {
            MicPermission::Granted => return self.open_mic(id, target, tx),
            MicPermission::Restricted => Fault::Restricted(kind),
            _ => Fault::Denied(kind),
        };
        self.record_event(id, RecordEvent::Refused(fault), tx);
    }

    /// Writes the sidecar, then starts capturing.
    fn open_mic(&mut self, id: &str, target: &RecordTarget, tx: &mut Tx) {
        let waker: Waker = Arc::new(self.record_wake());
        let Some(kit) = &self.recordings.kit else {
            return;
        };
        let mic = kit.devices.mic(&kit.dir.join(format!("{id}.m4a")));
        let file = format!("{id}.{}", mic.file_ext());
        if kit.store.create(target, RecordKind::Voice, &file).is_err() {
            let fault = Fault::StartFailed(RecordKind::Voice);
            return self.record_event(id, RecordEvent::Refused(fault), tx);
        }
        mic.set_waker(waker);
        mic.start();
        self.recordings.capture = Some(Capture {
            id: id.to_string(),
            target: target.clone(),
            mic,
        });
    }

    /// Feeds `event` to recording `id` and does what core says.
    pub(super) fn record_event(&mut self, id: &str, event: RecordEvent, tx: &mut Tx) {
        for effect in self.recordings.records.step(id, event) {
            match effect {
                RecordEffect::StopCapture => {
                    if let Some(c) = self.recordings.capture.take_if(|c| c.id == id) {
                        // An error is 0 seconds: core keeps the last elapsed time.
                        let stopped = c.mic.stop();
                        let duration = stopped.as_ref().map_or(0.0, |r| r.duration);
                        self.record_event(id, RecordEvent::Finished { duration }, tx);
                        self.save_recording(id, tx);
                        if stopped.is_err() {
                            self.record_event(id, RecordEvent::SaveFailed, tx);
                        }
                    }
                }
                RecordEffect::CancelCapture => {
                    if let Some(c) = self.recordings.capture.take_if(|c| c.id == id) {
                        c.mic.cancel();
                    }
                }
                RecordEffect::DeleteFiles => {
                    if let Some(kit) = &self.recordings.kit {
                        // What cannot be deleted stays and is restored: nothing is lost.
                        let _ = kit.store.delete(id);
                    }
                }
                RecordEffect::Announce(text) => tx.announce(text, LiveRegion::Polite),
                // The view carries it.
                RecordEffect::Note(_) => {}
            }
        }
    }

    /// An unfinished sidecar still restores its file, but the user hears of it.
    fn save_recording(&mut self, id: &str, tx: &mut Tx) {
        let r = &self.recordings;
        if let (Some(kit), Some((seconds, levels))) = (&r.kit, r.records.saved(id))
            && kit.store.finish(id, seconds, levels).is_err()
        {
            self.record_event(id, RecordEvent::SaveFailed, tx);
        }
    }

    /// Runs at every frame and when the device or a prompt wakes it: takes permission answers,
    /// reads the capture and arms the next tick while one runs. True when what is drawn moved.
    pub(super) fn record_poll(&mut self, clock: f64, tx: &mut Tx) -> bool {
        let answers = std::mem::take(
            &mut *self
                .recordings
                .answers
                .lock()
                .unwrap_or_else(PoisonError::into_inner),
        );
        let mut swapped = !answers.is_empty();
        for (id, target, answer) in answers {
            self.permission_answered(&id, &target, answer, tx);
        }

        let tick = Motion::RECORD_TICK.as_secs_f64();
        let mut ticked = false;
        if let Some(c) = &self.recordings.capture {
            let (id, target) = (c.id.clone(), c.target.clone());
            let (state, elapsed) = (capture_state(c.mic.state()), c.mic.elapsed());
            let level = c.mic.level();
            let held = self.card_focused(&target, tx);
            let before = self.phase_of(&target);
            if let Some(event) = capture_event(&state, RecordKind::Voice, elapsed) {
                let done = matches!(event, RecordEvent::Finished { .. });
                self.record_event(&id, event, tx);
                if done {
                    self.recordings.capture = None;
                    self.save_recording(&id, tx);
                }
            }
            let after = self.phase_of(&target);
            swapped |= before != after;
            let due = self.recordings.tick;
            if after == Some(RecordPhase::Recording) && due.is_some_and(|due| clock >= due - 1e-6) {
                self.record_event(&id, RecordEvent::Level(level), tx);
                self.record_event(&id, RecordEvent::Elapsed(elapsed), tx);
                ticked = true;
                swapped |= self.recordings.capture.is_none();
            }
            self.follow_focus(&target, before, held, tx);
        }

        if self.recordings.capture.is_some() {
            let due = self.recordings.tick.filter(|due| clock < *due - 1e-6);
            let due = due.unwrap_or_else(|| {
                let next = self.recordings.tick.unwrap_or(clock) + tick;
                if next > clock { next } else { clock + tick }
            });
            self.recordings.tick = Some(due);
            tx.wake_at_key(TICK, due);
        } else if self.recordings.tick.take().is_some() {
            tx.cancel_wake(TICK);
        }
        // A change no input caused eases; the bars and the time do not.
        if swapped {
            tx.animated();
        }
        swapped || ticked
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_real_account_records_into_its_data_folder_or_not_at_all() {
        let data = Path::new("/data/rusty-slack");
        assert_eq!(
            recordings_dir(false, Some(data)),
            Some(data.join("recordings"))
        );
        assert_eq!(recordings_dir(false, None), None);
        // The demo never records there.
        let demo = recordings_dir(true, Some(data)).unwrap();
        assert!(demo.starts_with(slack_core::demo_media_dir()));
    }
}
