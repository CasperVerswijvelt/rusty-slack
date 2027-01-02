//! Recording: what the composers ask of core's state machine (`slack_core::record`), which
//! decides, and what it answers. The capture that runs is in `capture`, the devices behind it in
//! `devices` (the real ones in `crate::microphone`), the files of earlier runs in `kept`.

mod camera_fake;
mod capture;
mod devices;
mod kept;
mod picture;
mod send;

pub use camera_fake::FakeCamera;
pub(crate) use devices::RecorderMic;
pub use devices::{Devices, FakeDevices, MicCapture};

use super::{Pane, Slot, State, WinId};
use capture::{Answers, Asked, Capture};
use rune::{Key, KeyEvent, Mods, NativeSurface, Tx};
use slack_core::record::{
    NOT_DELETED, RECORD_AUDIO_LABEL, RECORD_VIDEO_LABEL, RecordEffect, RecordEvent, RecordKind,
    RecordPhase, RecordTarget, RecordView, RecordingStore, Records, SENT_NOT_DELETED, ScreenFlags,
    SignOutNote, UNSUPPORTED_HELP, VIDEO_HELP, recorder_shown, video_supported,
};
use slack_core::{ClipKind, NEW_MESSAGE_KEY};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// Devices and where their recordings go.
struct Kit {
    devices: Box<dyn Devices>,
    dir: PathBuf,
    store: RecordingStore,
    /// Earlier recordings are still being read: nothing is recorded meanwhile.
    restoring: Option<kept::Restoring>,
}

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
    /// Nor video, whatever it can of voice.
    no_video: bool,
    /// What a test says of video, instead of the run.
    #[cfg(feature = "test-support")]
    video: Option<bool>,
    /// The recording whose Stop takes the focus from the control that started it.
    follow: Option<String>,
    /// The window that asked for the recording under way: its polls see to it.
    win: WinId,
    /// The one capture that runs.
    capture: Option<Capture>,
    /// A cancelled camera that still closes its file, which goes then.
    cancelled: Option<Capture>,
    /// Permission answers not yet taken.
    answers: Answers,
    /// When the next level and time are read.
    tick: Option<f64>,
    /// The last poll moved nothing but the time and the bars.
    ticked: bool,
    /// The recording whose card was drawn last, and where in the window.
    card: Option<(String, [f32; 4])>,
    /// The card was in sight since the last tick.
    seen: bool,
    /// Ticks in a row the capture's card was not.
    unseen: u32,
    /// Linux: ticks since the window of the capture lost the focus; `None` while it has it.
    lost: Option<u32>,
    /// Ticks since our tray menu opened, which takes the focus.
    pub(super) tray_menu: Option<u32>,
    /// What the open sign-out confirm says of recordings.
    sign_out: SignOutNote,
    /// Spoken at the next poll.
    say: Option<&'static str>,
    /// The last Esc stopped a recording: its repeats are spent.
    esc_held: bool,
    /// When a control of a card was last clicked.
    clicked: Option<f64>,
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

impl State {
    /// The pane of the window in turn that has the message box of `target`.
    fn pane_of(&self, target: &RecordTarget) -> Pane {
        let card = self.boxed_card(self.pane(Slot::Channel));
        let holds = |p: &Pane| self.pane_info(*p).is_some_and(|i| i.id == target.composer);
        if let Some(card) = card.filter(holds) {
            return card;
        }
        self.pane(match target.composer.contains(':') {
            true => Slot::Thread,
            false => Slot::Channel,
        })
    }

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

    /// Voice and video alike.
    pub fn set_recording_supported(&mut self, supported: bool) {
        self.recordings.unsupported = !supported;
        self.recordings.no_video = !supported;
    }

    /// What a build for `os` can record.
    pub fn set_recording_of(&mut self, os: &str) {
        self.set_recording_supported(rune::Recorder::supported());
        self.recordings.no_video = !video_supported(os);
    }

    /// The help of the record button of `kind`: its name, or why it is off.
    pub(super) fn record_help(&self, kind: RecordKind) -> &'static str {
        match kind {
            _ if self.recordings.unsupported => UNSUPPORTED_HELP,
            RecordKind::Video if self.recordings.no_video => UNSUPPORTED_HELP,
            RecordKind::Voice => RECORD_AUDIO_LABEL,
            RecordKind::Video if self.video_enabled() => RECORD_VIDEO_LABEL,
            RecordKind::Video => VIDEO_HELP,
        }
    }

    /// The camera's picture for recording `id`, while it is captured.
    pub(super) fn camera_picture(&self, id: &str) -> Option<&NativeSurface> {
        // One window draws it.
        let here = self.records_here();
        let capture = self.recordings.capture.as_ref();
        let capture = capture.filter(|c| here && c.id == id)?;
        Some(capture.picture.as_ref()?.surface())
    }

    pub(super) fn record_target(&self, composer: &str) -> RecordTarget {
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

    /// The record button of `kind` in `composer` works.
    pub(super) fn can_record_kind(&self, composer: &str, kind: RecordKind) -> bool {
        (kind == RecordKind::Voice || self.video_enabled()) && self.can_record(composer)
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
            && r.cancelled.is_none()
            && r.records.can_record(
                &self.record_target(composer),
                supported,
                self.recordings_restored(),
            )
    }

    /// The recordings of `team` made and not sent.
    pub(super) fn unsent_recordings(&self, team: &str) -> Vec<slack_core::UnsentRecording> {
        self.recordings.records.unsent_of(team)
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
    pub(super) fn record_pressed(
        &mut self,
        composer: &str,
        kind: RecordKind,
        opener: &str,
        tx: &mut Tx,
    ) {
        // Only a keyboard user's focus moves on to Stop.
        let follow = tx.by_keys() || tx.focus_within(opener);
        let id = self.start_recording(composer, kind, tx);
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

    /// The kind of player recording `id` plays on.
    pub(super) fn recording_clip_kind(&self, id: &str) -> ClipKind {
        let records = &self.recordings.records;
        let view = records.target_of(id).and_then(|t| records.view(t));
        match view.map(|v| v.kind) {
            Some(RecordKind::Video) => ClipKind::Video,
            _ => ClipKind::Audio,
        }
    }

    /// Keeps a still poster for each finished video recording whose card is on screen. True
    /// when one came or went.
    fn sync_posters(&mut self, known: ScreenFlags) -> bool {
        use RecordPhase as P;
        let shown = self.box_panes().into_iter().filter_map(|pane| {
            let composer = self.pane_info(pane)?.id;
            let view = self.recording_view(&composer)?;
            let ready = matches!(view.phase, P::Preview | P::Sending | P::Failed(_));
            let video = view.kind == RecordKind::Video && ready;
            (video && self.recorder_shown(&self.record_target(&composer), known)).then_some(view.id)
        });
        let shown: Vec<String> = shown.collect();
        // The other windows show theirs. While one has its turn, the main one's is in its place.
        let mut all = shown.clone();
        self.frame.posters = shown;
        for w in &self.workspaces {
            for w in w.ui.others.iter().chain([&w.ui.win]) {
                all.extend_from_slice(&w.frame.posters);
            }
        }
        self.show_posters(&all)
    }

    /// The window in turn sees to the recording under way: it was asked for there. The main one
    /// does when that window is gone.
    fn records_here(&self) -> bool {
        let win = self.recordings.win;
        let owner = if self.has_window(win) {
            win
        } else {
            WinId::MAIN
        };
        owner == self.win_id()
    }

    /// The card of `target` is on screen in some window.
    fn card_shown(&mut self, target: &RecordTarget) -> bool {
        let of = |(i, w): (usize, &super::WinUi)| {
            let of = w.channel.as_deref().map(slack_core::window_parts);
            let here = of.map(|(channel, _)| channel) == Some(target.channel())
                && self.workspaces[i].view.team_id == target.team;
            (here && w.native.is_open()).then_some(w.id)
        };
        let wins: Vec<WinId> = self.extras().filter_map(of).collect();
        let main = [WinId::MAIN].into_iter();
        main.chain(wins)
            .any(|id| self.in_turn_of(id, |s| s.recorder_shown(target, ScreenFlags::default())))
    }

    /// Playback of a recording stops when its card goes: its composer is hidden, or the
    /// recording is being sent or is gone. The recording stays.
    fn check_playback(&mut self, known: ScreenFlags) {
        let playing = self.playing_recording();
        let Some((pane, id)) = playing.filter(|(pane, _)| pane.win == self.win.id) else {
            return;
        };
        let records = &self.recordings.records;
        let target = records.target_of(id).filter(|t| self.pane_of(t) == pane);
        let shown = target.is_some_and(|target| {
            let view = records.view(target);
            view.is_some_and(|v| v.id == id && v.phase.ready())
                && self.recorder_shown(target, known)
        });
        if !shown {
            self.free_recording(|_, _| true);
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
        if let Some(next) = next.filter(|v| held && v.id != id) {
            let pre = self.pane_of(target).prefix();
            let part = if self.mic_busy() {
                "card"
            } else {
                self.play_part(&next)
            };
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
            let asked = Asked {
                id: view.id,
                target,
                kind: view.kind,
            };
            self.ask_permission(asked, tx);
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
            || !self.records_here()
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
        tx.focus_within(&format!("{}record-panel", self.pane_of(target).prefix()))
    }

    /// The control of the preview `view` that takes the focus: Play, or the bin of a video that
    /// has nothing to play.
    fn play_part(&self, view: &RecordView) -> &'static str {
        let there = || self.recording_file(&view.id).is_some_and(|p| p.is_file());
        match view.kind {
            RecordKind::Voice => "play",
            RecordKind::Video if !self.recording_cant_play(&view.id) && there() => "big",
            RecordKind::Video => "discard",
        }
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
        let pane = self.pane_of(target);
        let pre = pane.prefix();
        let ring = tx.focus_visible();
        match after.as_ref().map(|v| (&v.phase, v)) {
            Some((P::Recording, v)) if self.recordings.follow.as_ref() == Some(&v.id) => {
                self.recordings.follow = None;
                // A user who moved on while the prompt was up stays there.
                let openers = [
                    "composer-mic",
                    "composer-video",
                    "composer-plus",
                    "record-panel",
                ];
                if tx.focused_path().is_none()
                    || openers
                        .iter()
                        .any(|k| tx.focus_within(&format!("{pre}{k}")))
                {
                    tx.focus_when_shown(format!("{pre}record-stop"), ring);
                }
            }
            // Not the bin while there is a Play: a second Enter on Stop must not discard. A held key
            // presses nothing.
            Some((P::Preview, v))
                if held && matches!(before, Some(P::Recording | P::Finishing)) =>
            {
                let part = self.play_part(v);
                tx.focus_when_shown(format!("{pre}record-{part}"), ring);
            }
            None if held && before.is_some() => self.focus_composer(pane),
            _ => {}
        }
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
                RecordEffect::StopCapture => self.stop_capture(id, tx),
                RecordEffect::CancelCapture => {
                    self.cancel_capture(|c| c.id == id, tx.window_visible());
                }
                RecordEffect::DeleteFiles => delete = true,
                RecordEffect::Announce(text) => {
                    let win = match self.in_main() {
                        true => self.news_window(true),
                        false => self.win_id(),
                    };
                    self.say_in(win, text, tx);
                }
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
            self.save_failed(id, tx);
        }
    }

    /// The user hears that recording `id` did not save well, and whether its file is there.
    fn save_failed(&mut self, id: &str, tx: &mut Tx) {
        let kit = self.recordings.kit.as_ref();
        let event = if kit.is_some_and(|k| k.store.holds(id)) {
            RecordEvent::SaveFailed
        } else {
            RecordEvent::Lost
        };
        self.record_event(id, event, tx);
    }

    /// The card of recording `id` is drawn at `rect` of the window.
    pub(super) fn recorder_drawn(&mut self, id: &str, rect: [f32; 4]) {
        if self.records_here() {
            self.recordings.card = Some((id.to_string(), rect));
        }
    }

    /// The message box of `target` is on screen: core decides, from what the caller knows
    /// (`known`) and the state now. Never inside [`State::at`], which moves the active workspace.
    pub(super) fn recorder_shown(&self, target: &RecordTarget, known: ScreenFlags) -> bool {
        let pane = self.pane_of(target);
        let flags = ScreenFlags {
            card_box: pane.is_card(),
            new_message: self.new_msg.is_some(),
            thread_full: self.pane_full(),
            thread_closing: self.conv_ui(pane).thread_dismissed,
            sign_in: self.shows_signin(),
            window_closed: known.window_closed || self.in_main() && self.closed,
            viewer: self.viewer.is_some(),
            picker: self
                .picker
                .as_ref()
                .is_some_and(|p| p.covers_composer(pane)),
            ..known
        };
        recorder_shown(self.view_state(), target, flags)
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
