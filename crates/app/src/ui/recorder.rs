//! Recording: the devices behind it, the capture that runs and the poll that feeds core's state
//! machine (`slack_core::record`), which decides. The real devices are in `crate::microphone`,
//! the files of earlier runs in `kept`.

mod devices;
mod kept;
mod send;

pub(crate) use devices::RecorderMic;
pub use devices::{Devices, FakeDevices, MicCapture};

use super::{Pane, State, motion::Motion};
use rune::{
    Key, KeyEvent, LiveRegion, MicPermission, Mods, Picked, RecorderState, Tx, WakeKey, Waker,
};
use slack_core::NEW_MESSAGE_KEY;
use slack_core::record::{
    CaptureState, Fault, NOT_DELETED, RecordEffect, RecordEvent, RecordKind, RecordPhase,
    RecordTarget, RecordView, RecordingStore, Records, SENT_NOT_DELETED, ScreenFlags, SignOutNote,
    UNSUPPORTED_HELP, capture_event, enough_space, new_id, recorder_shown,
};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

const TICK: WakeKey = WakeKey::new(3);

/// Ticks a capture may run without its card in sight: a card that opens, or moves with its
/// thread to another place, takes a few frames.
const UNSEEN_TICKS: u32 = 5;

/// Devices and where their recordings go.
struct Kit {
    devices: Box<dyn Devices>,
    dir: PathBuf,
    store: RecordingStore,
    /// Earlier recordings are still being read: nothing is recorded meanwhile.
    restoring: Option<kept::Restoring>,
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
    /// The recordings whose last send went to the channel too.
    broadcast: HashSet<String>,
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
    /// The recording whose card was drawn last, and where in the window.
    card: Option<(String, [f32; 4])>,
    /// The card was in sight since the last tick.
    seen: bool,
    /// Ticks in a row the capture's card was not.
    unseen: u32,
    /// What the open sign-out confirm says of recordings.
    sign_out: SignOutNote,
    /// Spoken at the next poll.
    say: Option<&'static str>,
    /// The last Esc stopped a recording: its repeats are spent.
    esc_held: bool,
    /// When a control of a card was last clicked.
    clicked: Option<f64>,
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

/// The key of the mark in the card of recording `id`.
pub(super) fn card_key(id: &str) -> String {
    format!("record-mark-{id}")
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
        // The frame's border lies over the panes, empty.
        let frame = p.key.as_deref() == Some("chrome-border");
        small && !frame && !p.path.as_str().starts_with(card)
    })
}

fn pane_of(target: &RecordTarget) -> Pane {
    if target.composer.contains(':') {
        Pane::Thread
    } else {
        Pane::Channel
    }
}

impl State {
    /// Turns recording on, on `devices`, keeping files in `dir`. What earlier runs left there is
    /// read first, off this thread.
    pub fn set_recording(&mut self, devices: Box<dyn Devices>, dir: PathBuf) {
        self.record_on(devices, dir, || {});
    }

    /// [`State::set_recording`] whose reading waits until `go` is sent to or dropped.
    #[cfg(feature = "test-support")]
    pub fn set_recording_held(
        &mut self,
        devices: Box<dyn Devices>,
        dir: PathBuf,
        go: std::sync::mpsc::Receiver<()>,
    ) {
        self.record_on(devices, dir, move || {
            let _ = go.recv();
        });
    }

    fn record_on(
        &mut self,
        devices: Box<dyn Devices>,
        dir: PathBuf,
        before: impl FnOnce() + Send + 'static,
    ) {
        let store = RecordingStore::new(dir.clone());
        let restoring = Some(kept::restore(dir.clone(), before, self.record_wake()));
        self.recordings.kit = Some(Kit {
            devices,
            dir,
            store,
            restoring,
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
        // Hidden, not gone, until the workspace is signed in again.
        if !self.view_state().status.signed_in() {
            return None;
        }
        self.recordings.records.view(&self.record_target(composer))
    }

    /// The message box `composer` of this workspace holds an unsent recording.
    pub(super) fn recording_unsent(&self, composer: &str) -> bool {
        let team = &self.view_state().team_id;
        self.recordings.records.unsent(team, composer)
    }

    pub(super) fn can_record(&self, composer: &str) -> bool {
        let r = &self.recordings;
        let supported = r.kit.is_some() && !r.unsupported;
        // The New message pane records nothing: it has no conversation yet.
        composer != NEW_MESSAGE_KEY
            && self.view_state().status.signed_in()
            && r.records.can_record(
                &self.record_target(composer),
                supported,
                self.recordings_restored(),
            )
    }

    /// Send and Enter of `composer` go: core decides from its attached `files`, its text and
    /// its recording.
    pub(super) fn record_can_send(
        &self,
        composer: &str,
        files: Option<bool>,
        has_text: bool,
    ) -> bool {
        let target = self.record_target(composer);
        self.recordings.records.can_send(&target, files, has_text)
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

    /// The microphone is on or about to be: nothing plays, or it would be recorded.
    pub(super) fn mic_busy(&self) -> bool {
        self.recordings.records.active().is_some()
    }

    /// The file of recording `id`.
    pub(super) fn recording_file(&self, id: &str) -> Option<PathBuf> {
        Some(self.recordings.kit.as_ref()?.store.entry(id)?.path)
    }

    /// The length of recording `id`, where it was kept.
    pub(super) fn recording_length(&self, id: &str) -> Option<f64> {
        let (seconds, _) = self.recordings.records.saved(id)?;
        (seconds > 0.0).then_some(seconds)
    }

    /// Playback of a recording stops when its card goes: its composer is hidden, or the
    /// recording is being sent or is gone. The recording stays.
    fn check_playback(&mut self, known: ScreenFlags) {
        let Some((pane, id)) = self.playing_recording() else {
            return;
        };
        let records = &self.recordings.records;
        let target = records.target_of(id).filter(|t| pane_of(t) == pane);
        let shown = target.is_some_and(|target| {
            let view = records.view(target);
            view.is_some_and(|v| v.id == id && v.phase.ready())
                && self.recorder_shown(target, known)
        });
        if !shown {
            self.free_recording(|_, _| true);
        }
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
        // It would be recorded.
        self.pause_clip();
        let Some(kit) = &self.recordings.kit else {
            return;
        };
        if !enough_space(RecordKind::Voice, kit.devices.free_bytes(&kit.store)) {
            return self.record_event(&id, RecordEvent::Refused(Fault::DiskFull), tx);
        }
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
        if self.second_click(tx) && event == RecordEvent::Discard {
            return;
        }
        let target = self.record_target(composer);
        // Core keeps what it uploaded of a send that failed.
        let failed = matches!(self.phase_of(&target), Some(RecordPhase::Failed(_)));
        if failed && event == RecordEvent::Discard {
            self.command(slack_core::Command::DiscardRecording { id: id.to_string() });
        }
        self.record_step(&target, id, event, tx);
    }

    fn record_step(&mut self, target: &RecordTarget, id: &str, event: RecordEvent, tx: &mut Tx) {
        let held = self.card_focused(target, tx);
        let before = self.phase_of(target);
        self.record_event(id, event, tx);
        self.follow_focus(target, before, held, tx);
        // The composer's next recording shows: its Play, not its bin, has the focus, or its card
        // while another composer records.
        let next = self.recordings.records.view(target);
        if held && next.is_some_and(|v| v.id != id) {
            let pre = pane_of(target).prefix();
            let part = if self.mic_busy() { "card" } else { "play" };
            tx.focus_when_shown(format!("{pre}record-{part}"), tx.focus_visible());
        }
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
        if ev.key != Key::Escape {
            return false;
        }
        // The key that stopped a recording, held on, does nothing else.
        if tx.key_repeat() && self.recordings.esc_held {
            return true;
        }
        self.recordings.esc_held = false;
        if ev.mods != Mods::NONE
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
        self.recordings.esc_held = true;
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
            // Not the bin: a second Enter on Stop must not discard. A held key presses nothing.
            Some((P::Preview, _))
                if held && matches!(before, Some(P::Recording | P::Finishing)) =>
            {
                tx.focus_when_shown(format!("{pre}record-play"), ring);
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
        let known = ScreenFlags {
            window_hidden: !tx.window_visible(),
            ..ScreenFlags::default()
        };
        if !self.recorder_shown(target, known) {
            return self.record_event(id, RecordEvent::Hidden, tx);
        }
        let kind = RecordKind::Voice;
        let fault = match answer {
            MicPermission::Granted => {
                self.record_event(id, RecordEvent::Granted, tx);
                return self.open_mic(id, target, tx);
            }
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
        self.recordings.unseen = 0;
        self.recordings.capture = Some(Capture {
            id: id.to_string(),
            target: target.clone(),
            mic,
        });
    }

    /// Feeds `event` to recording `id` and does what core says.
    pub(super) fn record_event(&mut self, id: &str, event: RecordEvent, tx: &mut Tx) {
        let failed = match event {
            RecordEvent::Discard => Some(NOT_DELETED),
            RecordEvent::Sent => Some(SENT_NOT_DELETED),
            _ => None,
        };
        let mut delete = false;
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
                RecordEffect::DeleteFiles => delete = true,
                RecordEffect::Announce(text) => tx.announce(text, LiveRegion::Polite),
            }
        }
        // Last: a delete that failed has the last word.
        if delete {
            self.free_recording(|_, playing| playing == id);
            self.delete_recording(id, failed, tx);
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

    /// The card of recording `id` is drawn at `rect` of the window.
    pub(super) fn recorder_drawn(&mut self, id: &str, rect: [f32; 4]) {
        self.recordings.card = Some((id.to_string(), rect));
    }

    /// Asks what the window shows at the dot and at Stop of recording `id`: its card is in sight
    /// while one of the two is.
    fn look_for_card(&self, id: &str, tx: &mut Tx) {
        let card = self.recordings.card.as_ref();
        let Some(&(_, [x, y, w, h])) = card.filter(|(of, _)| of == id) else {
            return;
        };
        for at in [x + h / 4.0, x + w - h / 2.0] {
            let key = card_key(id);
            tx.elements_at(at, y + h / 2.0, move |s: &mut State, stack, tx| {
                s.recordings.seen |= in_sight(&stack, &key);
                tx.live_only();
            });
        }
    }

    /// The message box of `target` is on screen: core decides, from what the caller knows
    /// (`known`) and the state now. Never inside [`State::at`], which moves the active workspace.
    fn recorder_shown(&self, target: &RecordTarget, known: ScreenFlags) -> bool {
        let pane = pane_of(target);
        let flags = ScreenFlags {
            new_message: self.new_msg.is_some(),
            thread_full: self.thread_full(),
            thread_closing: self.thread_dismissed,
            sign_in: self.shows_signin(),
            window_closed: known.window_closed || self.closed,
            viewer: self.viewer.is_some(),
            picker: self
                .picker
                .as_ref()
                .is_some_and(|p| p.covers_composer(pane)),
            ..known
        };
        recorder_shown(self.view_state(), target, flags)
    }

    /// The one rule: a microphone is never on without its recorder on screen. A recording that is
    /// hidden stops and is kept; one that asks or starts is dropped. True when something stopped.
    fn check_capture(&mut self, known: ScreenFlags, tx: &mut Tx) -> bool {
        let active = self.recordings.records.active();
        let active = active.map(|(id, target)| (id.to_string(), target.clone()));
        // Dropping a capture core no longer knows stops its device.
        let known_id = active.as_ref().map(|(id, _)| id);
        let orphan = (self.recordings.capture).take_if(|c| Some(&c.id) != known_id);
        let Some((id, target)) = active else {
            return orphan.is_some();
        };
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

    /// The window or the person went away (`known` says how): the poll's rule, now.
    pub(super) fn record_away(&mut self, known: ScreenFlags, tx: &mut Tx) {
        self.record_sync(tx.clock(), known, tx);
    }

    /// Runs at every frame and when the device or a prompt wakes it. True when what is drawn
    /// moved.
    pub(super) fn record_poll(&mut self, clock: f64, tx: &mut Tx) -> bool {
        let known = ScreenFlags {
            window_hidden: !tx.window_visible(),
            ..ScreenFlags::default()
        };
        let restored = self.take_restored() | self.take_recording_outcomes(tx);
        let moved = self.record_sync(clock, known, tx);
        self.say_kept(tx);
        moved || restored
    }

    /// Reads the capture, stops one that is hidden, takes permission answers and arms the next
    /// tick while a capture runs. In this order: what was captured is kept, and a late yes
    /// starts nothing hidden.
    fn record_sync(&mut self, clock: f64, known: ScreenFlags, tx: &mut Tx) -> bool {
        let tick = Motion::RECORD_TICK.as_secs_f64();
        let due = (self.recordings.tick).is_some_and(|due| clock >= due - 1e-6);
        let mut swapped = false;
        let mut ticked = false;
        if let Some(c) = &self.recordings.capture {
            let (id, target) = (c.id.clone(), c.target.clone());
            let (state, elapsed) = (capture_state(c.mic.state()), c.mic.elapsed());
            let level = c.mic.level();
            if due {
                let seen = std::mem::take(&mut self.recordings.seen);
                self.recordings.unseen = if seen { 0 } else { self.recordings.unseen + 1 };
                self.look_for_card(&id, tx);
            }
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
            if after == Some(RecordPhase::Recording) && due {
                self.record_event(&id, RecordEvent::Level(level), tx);
                self.record_event(&id, RecordEvent::Elapsed(elapsed), tx);
                ticked = true;
                swapped |= self.recordings.capture.is_none();
            }
            self.follow_focus(&target, before, held, tx);
        }
        swapped |= self.check_capture(known, tx);
        self.check_playback(known);

        let answers = std::mem::take(
            &mut *self
                .recordings
                .answers
                .lock()
                .unwrap_or_else(PoisonError::into_inner),
        );
        swapped |= !answers.is_empty();
        for (id, target, answer) in answers {
            self.permission_answered(&id, &target, answer, tx);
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
    use rune::{Env, Runtime};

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

    #[test]
    fn a_capture_core_no_longer_knows_is_stopped() {
        let dir = std::env::temp_dir().join(format!("rusty-slack-orphan-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut state = State::new(None, None, chrono_tz::Tz::UTC);
        state.set_recording(Box::new(FakeDevices::default()), dir.clone());
        let mut rt = Runtime::new(
            state,
            super::super::view,
            (800.0, 600.0),
            Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt.update(|s, _| {
            let mic = FakeDevices::default().mic(&dir.join("a.m4a"));
            mic.start();
            s.recordings.capture = Some(Capture {
                id: "a".into(),
                target: s.record_target("C1"),
                mic,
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
}
