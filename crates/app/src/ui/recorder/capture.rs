//! The one capture that runs: permission first, then the device, then the poll that feeds core
//! what it reads and stops a capture nobody sees.

use super::super::{State, WinId, bounds, motion::Motion, record::BIN_FROM_RIGHT};
use super::{MicCapture, card_key, picture::Picture};
use rune::{MicPermission, Picked, RecorderState, Tx, WakeKey};
use slack_camera::{CameraCapture, CameraState, Limits};
use slack_core::record::{
    CaptureState, Fault, MAX_RECORD_SECONDS, RecordEvent, RecordKind, RecordPhase, RecordTarget,
    ScreenFlags, capture_event, enough_space, new_id, video_available,
};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

const TICK: WakeKey = WakeKey::new(3);

/// Ticks a capture may run without its card in sight: a card that opens, or moves with its
/// thread to another place, takes a few frames.
const UNSEEN_TICKS: u32 = 5;

/// Ticks the window of a capture may be without the focus on Linux: long enough to hear that
/// our tray menu took it.
const LOST_TICKS: u32 = 3;

/// And with that menu open: one left for another window must not keep the microphone on.
const TRAY_TICKS: u32 = 100;

/// A menu opened these many ticks before the focus went still counts as what took it.
const TRAY_BEFORE: u32 = 10;

pub(super) enum Device {
    Mic(Box<dyn MicCapture>),
    Camera(Box<dyn CameraCapture>),
}

impl Device {
    fn kind(&self) -> RecordKind {
        match self {
            Device::Mic(_) => RecordKind::Voice,
            Device::Camera(_) => RecordKind::Video,
        }
    }

    /// Before a read of the state: only a fake camera moves by it.
    fn tick(&self, clock: f64) {
        if let Device::Camera(camera) = self {
            camera.tick(clock);
        }
    }

    fn state(&self) -> CaptureState {
        match self {
            Device::Mic(mic) => mic_state(mic.state()),
            Device::Camera(camera) => camera_state(camera.state()),
        }
    }

    fn elapsed(&self) -> f64 {
        match self {
            Device::Mic(mic) => mic.elapsed(),
            Device::Camera(camera) => camera.elapsed(),
        }
    }

    /// A video has none.
    fn level(&self) -> Option<f32> {
        match self {
            Device::Mic(mic) => Some(mic.level()),
            Device::Camera(_) => None,
        }
    }

    /// Closes the file. How that went ([`State::end_capture`]), or `None` while a camera is
    /// still at it: it wakes the app when it is done.
    fn stop(&self) -> Option<RecordEvent> {
        match self {
            Device::Mic(mic) => Some(match mic.stop() {
                Ok(r) => RecordEvent::Finished {
                    duration: r.duration,
                },
                Err(_) => RecordEvent::SaveFailed,
            }),
            Device::Camera(camera) => {
                camera.stop();
                match camera.state() {
                    CameraState::Starting | CameraState::Recording | CameraState::Finishing => None,
                    CameraState::Done { duration, .. } => Some(RecordEvent::Finished { duration }),
                    CameraState::Interrupted { duration, .. } => {
                        Some(RecordEvent::Interrupted { duration })
                    }
                    CameraState::Idle | CameraState::Failed(_) => Some(RecordEvent::SaveFailed),
                }
            }
        }
    }

    /// Waits up to `limit` for a camera to close its file.
    fn wait(&self, limit: Duration) -> bool {
        match self {
            Device::Mic(_) => true,
            Device::Camera(camera) => camera.wait_finished(limit),
        }
    }

    /// Ends the capture and deletes its file, a camera's once it is closed.
    pub(super) fn cancel(&self) {
        match self {
            Device::Mic(mic) => mic.cancel(),
            Device::Camera(camera) => camera.cancel(),
        }
    }
}

pub(super) struct Capture {
    pub(super) id: String,
    pub(super) target: RecordTarget,
    pub(super) device: Device,
    /// What the camera sees.
    pub(super) picture: Option<Picture>,
}

impl Drop for Capture {
    /// However a capture goes, its device stops and keeps the file. After a stop or a cancel
    /// this changes nothing. A camera does it by itself.
    fn drop(&mut self) {
        if let Device::Mic(mic) = &self.device {
            let _ = mic.stop();
        }
    }
}

/// The recording that waits for a permission.
pub(super) struct Asked {
    pub(super) id: String,
    pub(super) target: RecordTarget,
    pub(super) kind: RecordKind,
}

/// What the user said to a prompt for `of`: a video asks for the camera, then the microphone.
pub(super) struct Answer {
    asked: Asked,
    of: RecordKind,
    said: MicPermission,
}

pub(super) type Answers = Arc<Mutex<Vec<Answer>>>;

fn mic_state(state: RecorderState) -> CaptureState {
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

fn camera_state(state: CameraState) -> CaptureState {
    match state {
        CameraState::Idle | CameraState::Finishing => CaptureState::Idle,
        CameraState::Starting => CaptureState::Starting,
        CameraState::Recording => CaptureState::Recording,
        CameraState::Done { .. } => CaptureState::Stopped,
        CameraState::Interrupted { .. } => CaptureState::Interrupted("the camera stopped".into()),
        CameraState::Failed(error) => CaptureState::Failed(error.to_string()),
    }
}

/// Of the elements at a point, topmost first, none lies over the card marked `mark`. What spans
/// the whole window is a dialog's scrim, which lets the card through.
fn in_sight(stack: &[Picked], mark: &str) -> bool {
    let at = |p: &Picked| p.key.as_deref() == Some(mark);
    let (Some(i), Some(window)) = (stack.iter().position(at), stack.last()) else {
        return false;
    };
    let own = stack[i].path.as_str();
    let card = own.rsplit_once('/').map_or(own, |(card, _)| card);
    let window = window.rect;
    !stack[..i].iter().any(|p| {
        let small = p.rect[2] < window[2] - 1.0 || p.rect[3] < window[3] - 1.0;
        // The frame's border lies over the panes and popups' area over the window, both empty.
        let empty = matches!(p.key.as_deref(), Some("chrome-border" | bounds::BELOW_BAR));
        small && !empty && !p.path.as_str().starts_with(card)
    })
}

impl State {
    /// Video may be recorded in this run.
    pub(super) fn video_enabled(&self) -> bool {
        if self.recordings.no_video {
            return false;
        }
        #[cfg(feature = "test-support")]
        if let Some(on) = self.recordings.video {
            return on;
        }
        video_available(self.demo)
    }

    /// Turns video on or off, whatever this run is.
    #[cfg(feature = "test-support")]
    pub fn set_video_available(&mut self, on: bool) {
        self.recordings.video = Some(on);
    }

    /// Starts a video clip in `composer`, whether its button is there or not.
    #[cfg(feature = "test-support")]
    pub fn start_video(&mut self, composer: &str, tx: &mut Tx) {
        self.start_recording(composer, RecordKind::Video, tx);
    }

    /// Asks first, and starts only on a yes. The new recording's id. The last gate before the
    /// camera: a real account asks for nothing while video is off.
    pub(super) fn start_recording(
        &mut self,
        composer: &str,
        kind: RecordKind,
        tx: &mut Tx,
    ) -> Option<String> {
        if !self.can_record_kind(composer, kind) {
            return None;
        }
        let target = self.record_target(composer);
        let id = new_id();
        let records = &mut self.recordings.records;
        if !records.begin(&target, kind, id.clone()) {
            return None;
        }
        let asked = Asked {
            id: id.clone(),
            target,
            kind,
        };
        self.ask_permission(asked, tx);
        Some(id)
    }

    /// Reads the device and the permission answers on the UI thread, from any thread and also
    /// while no window shows and no poll runs.
    pub(super) fn record_wake(&self) -> impl Fn() + Clone + Send + Sync + 'static {
        let app = self.app.clone();
        move || {
            if let Some(app) = &app {
                // In the main window's turn: another one's poll hears of it by the wake.
                app.update_if(|s, tx| s.record_poll(tx.clock(), tx) || !s.records_here());
            }
        }
    }

    pub(super) fn ask_permission(&mut self, asked: Asked, tx: &mut Tx) {
        // It would be recorded.
        self.pause_clip();
        self.recordings.win = self.win_id();
        let Some(kit) = &self.recordings.kit else {
            return;
        };
        if !enough_space(asked.kind, kit.devices.free_bytes(&kit.store)) {
            return self.record_event(&asked.id, RecordEvent::Refused(Fault::DiskFull), tx);
        }
        let first = asked.kind;
        self.ask_for(asked, first, tx);
    }

    /// Asks for the device `of` for the recording `asked`.
    fn ask_for(&mut self, asked: Asked, of: RecordKind, tx: &mut Tx) {
        let Some(kit) = &self.recordings.kit else {
            return;
        };
        match kit.devices.permission(of) {
            MicPermission::Undetermined => {
                let (answers, wake) = (self.recordings.answers.clone(), self.record_wake());
                let done = move |said| {
                    let mut answers = answers.lock().unwrap_or_else(PoisonError::into_inner);
                    answers.push(Answer { asked, of, said });
                    drop(answers);
                    wake();
                };
                kit.devices.request(of, Box::new(done));
            }
            said => self.permission_answered(Answer { asked, of, said }, tx),
        }
    }

    /// A yes that comes after the bin starts nothing.
    fn permission_answered(&mut self, answer: Answer, tx: &mut Tx) {
        let Answer { asked, of, said } = answer;
        let Asked { id, target, kind } = &asked;
        if !self.recordings.records.is_asking(id) {
            return;
        }
        let known = ScreenFlags {
            window_hidden: !tx.window_visible(),
            ..ScreenFlags::default()
        };
        if !self.recorder_shown(target, known) {
            return self.record_event(id, RecordEvent::Hidden, tx);
        }
        let fault = match said {
            MicPermission::Granted if *kind == RecordKind::Video && of == RecordKind::Video => {
                return self.ask_for(asked, RecordKind::Voice, tx);
            }
            MicPermission::Granted => {
                self.record_event(id, RecordEvent::Granted, tx);
                return self.open(&asked, tx);
            }
            MicPermission::Restricted => Fault::Restricted(of),
            _ => Fault::Denied(of),
        };
        self.record_event(id, RecordEvent::Refused(fault), tx);
    }

    /// Writes the sidecar, then starts capturing.
    fn open(&mut self, asked: &Asked, tx: &mut Tx) {
        let Asked { id, target, kind } = asked;
        let wake = self.record_wake();
        let Some(kit) = &self.recordings.kit else {
            return;
        };
        let (device, ext) = match kind {
            RecordKind::Voice => {
                let mic = kit.devices.mic(&kit.dir.join(format!("{id}.m4a")));
                let ext = mic.file_ext().to_string();
                (Device::Mic(mic), ext)
            }
            RecordKind::Video => (Device::Camera(kit.devices.camera()), "mov".to_string()),
        };
        let file = format!("{id}.{ext}");
        if kit.store.create(target, *kind, &file).is_err() {
            let fault = Fault::StartFailed(*kind);
            return self.record_event(id, RecordEvent::Refused(fault), tx);
        }
        let picture = match &device {
            Device::Mic(mic) => {
                mic.set_waker(Arc::new(wake));
                mic.start();
                None
            }
            Device::Camera(camera) => {
                camera.set_waker(Box::new(wake));
                let picture = Picture::new(self.app.clone());
                let limits = Limits::new(MAX_RECORD_SECONDS);
                camera.start(&kit.dir.join(file), limits, picture.sink());
                Some(picture)
            }
        };
        self.recordings.unseen = 0;
        self.recordings.lost = None;
        self.recordings.capture = Some(Capture {
            id: id.clone(),
            target: target.clone(),
            device,
            picture,
        });
    }

    /// The capture `c` ended: its last picture goes with the card that fades out, or now when no
    /// card does (`visible`: the window shows), since what is not drawn is not let go.
    fn end_picture(&self, c: &mut Capture, visible: bool) {
        let fades = visible && self.recorder_shown(&c.target, ScreenFlags::default());
        if let Some(picture) = c.picture.take().filter(|_| !fades) {
            picture.clear();
        }
    }

    /// Core wants recording `id` stopped. A camera that needs time for its file stays the
    /// capture until the poll reads that it is done, so nothing else records meanwhile.
    pub(super) fn stop_capture(&mut self, id: &str, tx: &mut Tx) {
        let capture = self.recordings.capture.as_ref().filter(|c| c.id == id);
        if let Some(end) = capture.and_then(|c| c.device.stop()) {
            self.end_capture(id, end, tx);
        }
    }

    /// The device of recording `id` closed its file: lets it go and finishes the sidecar. `end`
    /// is `SaveFailed` when the file did not close well.
    fn end_capture(&mut self, id: &str, end: RecordEvent, tx: &mut Tx) {
        if let Some(mut c) = self.recordings.capture.take_if(|c| c.id == id) {
            self.end_picture(&mut c, tx.window_visible());
        }
        let failed = end == RecordEvent::SaveFailed;
        let end = if failed {
            // Core keeps the last elapsed time then.
            let recorded = 0.0;
            RecordEvent::Finished { duration: recorded }
        } else {
            end
        };
        self.record_event(id, end, tx);
        self.save_recording(id, tx);
        if failed {
            self.save_failed(id, tx);
        }
    }

    /// Cancels the capture when `which` names it. A camera is held until its file is closed and
    /// gone: until then nothing records. `visible` as for [`State::end_picture`].
    pub(super) fn cancel_capture(&mut self, which: impl FnOnce(&Capture) -> bool, visible: bool) {
        if let Some(mut c) = self.recordings.capture.take_if(|c| which(c)) {
            c.device.cancel();
            self.end_picture(&mut c, visible);
            self.recordings.cancelled = Some(c).filter(|c| !c.device.wait(Duration::ZERO));
        }
    }

    /// The app quits: waits up to `limit` in all for a camera to close its file, which is saved,
    /// and for a cancelled one to delete it. Past that the sidecar stays for the next launch.
    pub(in crate::ui) fn finish_capture(&mut self, limit: Duration, tx: &mut Tx) {
        let start = Instant::now();
        if let Some(c) = &self.recordings.capture {
            let id = c.id.clone();
            if c.device.wait(limit) {
                self.stop_capture(&id, tx);
            }
        }
        if let Some(kit) = &self.recordings.kit {
            kit.devices.wait_idle(limit.saturating_sub(start.elapsed()));
        }
    }

    /// Asks what the window shows at both ends of the controls of recording `id`: its card is in
    /// sight while one of the two is.
    fn look_for_card(&self, id: &str, kind: RecordKind, tx: &mut Tx) {
        let card = self.recordings.card.as_ref();
        let Some(&(_, [x, y, w, h])) = card.filter(|(of, _)| of == id) else {
            return;
        };
        // The dot of a voice card, the bin of a video's bar; then Stop.
        let first = match kind {
            RecordKind::Voice => x + h / 4.0,
            RecordKind::Video => x + w - h * BIN_FROM_RIGHT,
        };
        for at in [first, x + w - h / 2.0] {
            let key = card_key(id);
            tx.elements_at(at, y + h / 2.0, move |s: &mut State, stack, tx| {
                s.recordings.seen |= in_sight(&stack, &key);
                tx.live_only();
            });
        }
    }

    /// The one rule: a microphone is never on without its recorder on screen. A recording that is
    /// hidden stops and is kept; one that asks or starts is dropped. True when something stopped.
    fn check_capture(&mut self, known: ScreenFlags, tx: &mut Tx) -> bool {
        let active = self.recordings.records.active();
        let active = active.map(|(id, target)| (id.to_string(), target.clone()));
        // Dropping a capture core no longer knows stops its device.
        let known_id = active.as_ref().map(|(id, _)| id);
        let orphan = (self.recordings.capture).take_if(|c| Some(&c.id) != known_id);
        if let Some(picture) = orphan.as_ref().and_then(|c| c.picture.as_ref()) {
            picture.clear();
        }
        let Some((id, target)) = active else {
            return orphan.is_some();
        };
        // Its device was told to stop: the poll waits for the file.
        if self.phase_of(&target) == Some(RecordPhase::Finishing) {
            return orphan.is_some();
        }
        // Looking at the window needs no list of surfaces: what no flag names stops here.
        let r = &self.recordings;
        let seen = r.capture.is_none() || r.unseen < UNSEEN_TICKS;
        if seen && self.recorder_shown(&target, known) {
            return orphan.is_some();
        }
        // The focus follows only on a card that is still there, as when the window hides.
        let there = seen && self.recorder_shown(&target, ScreenFlags::default());
        let held = there && self.card_focused(&target, tx);
        let before = self.phase_of(&target);
        self.record_event(&id, RecordEvent::Hidden, tx);
        self.follow_focus(&target, before, held, tx);
        true
    }

    /// The window in turn got or lost the focus. Linux never says that a window is covered,
    /// so there the focus stands for it. Only a change counts: a window that has not reported
    /// yet keeps recording.
    pub(in crate::ui) fn record_focus(&mut self, focused: bool) {
        if self.os != "linux" || !self.records_here() {
            return;
        }
        let r = &mut self.recordings;
        r.lost = (!focused && r.capture.is_some()).then_some(0);
        if focused {
            r.tray_menu = None;
        }
    }

    /// The window of the capture has been without the focus for too long.
    fn left_window(&self) -> bool {
        let r = &self.recordings;
        r.lost.is_some_and(|lost| {
            let menu = r.tray_menu.is_some_and(|menu| menu <= lost + TRAY_BEFORE);
            lost >= if menu { TRAY_TICKS } else { LOST_TICKS }
        })
    }

    /// The window in turn went away (`known` says how): the poll's rule, now. What a camera
    /// still has to write, the main window waits for.
    pub(in crate::ui) fn record_away(&mut self, known: ScreenFlags, tx: &mut Tx) {
        let own = self.records_here();
        self.record_sync(tx.clock(), known, tx);
        if own && !self.in_main() {
            self.recordings.win = WinId::MAIN;
            if self.recordings.tick.take().is_some() {
                tx.cancel_wake(TICK);
            }
        }
    }

    /// The window of the recording under way is gone, conversation and all: the main one ends it.
    pub(in crate::ui) fn record_orphaned(&mut self, known: ScreenFlags, tx: &mut Tx) {
        if !self.has_window(self.recordings.win) {
            self.recordings.win = WinId::MAIN;
            self.in_turn_of(WinId::MAIN, |s| s.record_away(known, tx));
        }
    }

    /// The person went away, from every window.
    pub(in crate::ui) fn record_away_all(&mut self, known: ScreenFlags, tx: &mut Tx) {
        let win = self.recordings.win;
        if win != WinId::MAIN && self.has_window(win) {
            self.in_turn_of(win, |s| s.record_away(known, tx));
        }
        self.record_away(known, tx);
    }

    /// Runs at every frame and when the device or a prompt wakes it. True when what is drawn
    /// moved.
    pub(in crate::ui) fn record_poll(&mut self, clock: f64, tx: &mut Tx) -> bool {
        let known = ScreenFlags {
            window_hidden: !tx.window_visible(),
            ..ScreenFlags::default()
        };
        // The app's part of it is the main window's.
        if !self.in_main() {
            return self.record_sync(clock, known, tx);
        }
        let restored = self.take_restored() | self.take_recording_outcomes(tx);
        let moved = self.record_sync(clock, known, tx);
        self.say_kept(tx);
        moved || restored
    }

    /// What the window in turn has of recordings: the one under way if it is its own, the one
    /// that plays there, and its posters.
    fn record_sync(&mut self, clock: f64, known: ScreenFlags, tx: &mut Tx) -> bool {
        let moved = self.records_here() && self.capture_sync(clock, known, tx);
        self.check_playback(known);
        // After the answers: a card they bring or take counts now.
        let posters = self.sync_posters(known);
        moved || posters
    }

    /// Reads the capture, stops one that is hidden, takes permission answers and arms the next
    /// tick while a capture runs. In this order: what was captured is kept, and a late yes
    /// starts nothing hidden.
    fn capture_sync(&mut self, clock: f64, known: ScreenFlags, tx: &mut Tx) -> bool {
        let tick = Motion::RECORD_TICK.as_secs_f64();
        let due = (self.recordings.tick).is_some_and(|due| clock >= due - 1e-6);
        // The record buttons work again.
        let cancelled = &mut self.recordings.cancelled;
        let freed = cancelled.take_if(|c| c.device.wait(Duration::ZERO));
        let mut swapped = freed.is_some();
        let mut ticked = false;
        if due {
            let r = &mut self.recordings;
            for ticks in [&mut r.lost, &mut r.tray_menu].into_iter().flatten() {
                *ticks = ticks.saturating_add(1);
            }
        }
        if let Some(c) = &self.recordings.capture {
            let (id, target) = (c.id.clone(), c.target.clone());
            let kind = c.device.kind();
            // Not at every wake: a fake camera's picture is one.
            if due || self.recordings.tick.is_none() {
                c.device.tick(clock);
            }
            let (state, elapsed) = (c.device.state(), c.device.elapsed());
            let level = c.device.level();
            if due {
                let seen = std::mem::take(&mut self.recordings.seen);
                self.recordings.unseen = if seen { 0 } else { self.recordings.unseen + 1 };
                self.look_for_card(&id, kind, tx);
            }
            // A file can close late, with another conversation's card in its place.
            let held = self.recorder_shown(&target, ScreenFlags::default())
                && self.card_focused(&target, tx);
            let before = self.phase_of(&target);
            if let Some(event) = capture_event(&state, kind, elapsed) {
                let told = before == Some(RecordPhase::Finishing);
                match event {
                    RecordEvent::Finished { .. } => self.end_capture(&id, event, tx),
                    RecordEvent::Interrupted { .. } if told => self.end_capture(&id, event, tx),
                    RecordEvent::Refused(_) if told => {
                        self.end_capture(&id, RecordEvent::SaveFailed, tx);
                    }
                    // Core stops or cancels a device that ended.
                    _ => self.record_event(&id, event, tx),
                }
            }
            if self.left_window() {
                self.record_event(&id, RecordEvent::Unfocused, tx);
            }
            let after = self.phase_of(&target);
            swapped |= before != after;
            if after == Some(RecordPhase::Recording) && due {
                if let Some(level) = level {
                    self.record_event(&id, RecordEvent::Level(level), tx);
                }
                self.record_event(&id, RecordEvent::Elapsed(elapsed), tx);
                ticked = true;
                swapped |= self.recordings.capture.is_none();
            }
            self.follow_focus(&target, before, held, tx);
        }
        swapped |= self.check_capture(known, tx);

        let answers = std::mem::take(
            &mut *self
                .recordings
                .answers
                .lock()
                .unwrap_or_else(PoisonError::into_inner),
        );
        swapped |= !answers.is_empty();
        for answer in answers {
            self.permission_answered(answer, tx);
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
        self.recordings.ticked = ticked && !swapped;
        swapped || ticked
    }

    /// The last poll moved nothing but the time and the bars, which only this window draws.
    pub(in crate::ui) fn record_ticked(&mut self) -> bool {
        std::mem::take(&mut self.recordings.ticked)
    }
}

#[cfg(test)]
mod tests {
    use super::super::{FakeDevices, picture::holds};
    use super::*;
    use crate::ui::Devices;
    use rune::{Env, Runtime};

    #[test]
    fn a_capture_core_no_longer_knows_is_stopped() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().to_path_buf();
        let mut state = State::new(None, None, chrono_tz::Tz::UTC);
        state.set_recording(Box::new(FakeDevices::default()), dir.clone());
        let mut rt = Runtime::new(state, crate::ui::view, (800.0, 600.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt.update(|s, _| {
            let mic = FakeDevices::default().mic(&dir.join("a.m4a"));
            mic.start();
            s.recordings.capture = Some(Capture {
                id: "a".into(),
                target: s.record_target("C1"),
                device: Device::Mic(mic),
                picture: None,
            });
            s.recordings.tick = Some(0.1);
        });
        for _ in 0..20 {
            rt.frame(0.05);
        }
        rt.update(|s, tx| {
            s.record_poll(0.0, tx);
            assert!(s.recordings.capture.is_none());
            assert!(s.recordings.tick.is_none(), "no wake");
        });
        assert!(dir.join("a.wav").exists(), "the file is kept");
    }

    #[test]
    fn no_picture_is_kept_of_a_capture_that_ends_off_screen() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().to_path_buf();
        type End = fn(&mut State, &mut Tx);
        let ends: [(&str, End); 3] = [
            ("cancelled", |s, _| s.cancel_capture(|_| true, false)),
            ("not saved", |s, tx| {
                s.end_capture("a", RecordEvent::SaveFailed, tx);
            }),
            ("unknown to core", |s, tx| {
                s.record_poll(0.0, tx);
            }),
        ];
        for (what, end) in ends {
            let mut state = State::new(None, None, chrono_tz::Tz::UTC);
            state.set_recording(Box::new(FakeDevices::default()), dir.clone());
            let picture = Picture::new(None);
            let surface = picture.surface().clone();
            picture.sink()(slack_camera::Frame::Bgra {
                w: 2,
                h: 2,
                data: vec![0; 16],
            });
            state.recordings.capture = Some(Capture {
                id: "a".into(),
                target: state.record_target("C1"),
                device: Device::Camera(FakeDevices::default().camera()),
                picture: Some(picture),
            });
            let mut rt = Runtime::new(state, crate::ui::view, (800.0, 600.0), Env::new(true, 1.0));
            rt.update(end);
            assert!(rt.state.recordings.capture.is_none(), "{what}");
            assert!(!holds(&surface), "{what}");
        }
    }

    /// Core reads the camera's error texts: what each one shows.
    #[test]
    fn camera_errors_show_their_cards() {
        use RecordKind::{Video, Voice};
        use slack_camera::CameraError as E;
        for (error, fault) in [
            (E::NoCamera, Fault::NoDevice(Video)),
            (E::NoMicrophone, Fault::NoDevice(Voice)),
            (E::MissingUsageString, Fault::StartFailed(Video)),
            (E::Start("why".into()), Fault::StartFailed(Video)),
            (E::Save("why".into()), Fault::StartFailed(Video)),
            (E::Unsupported, Fault::StartFailed(Video)),
        ] {
            let state = camera_state(CameraState::Failed(error.clone()));
            assert_eq!(
                capture_event(&state, Video, 0.0),
                Some(RecordEvent::Refused(fault)),
                "{error:?}"
            );
        }
    }
}
