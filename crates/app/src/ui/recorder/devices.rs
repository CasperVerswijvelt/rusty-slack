//! What a recording is made with: the microphone, the camera and the system behind them, and
//! fakes of all three.
//! The real ones are in `crate::microphone`.

use super::FakeCamera;
use rune::{FakeMicrophone, MicPermission, Recorder, RecorderState, Recording, Waker};
use slack_camera::CameraCapture;
use slack_core::record::{RecordKind, RecordingStore};
use std::path::Path;
use std::time::Duration;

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
    /// A camera, with the microphone it records along; nothing is captured before
    /// [`CameraCapture::start`].
    fn camera(&self) -> Box<dyn CameraCapture> {
        slack_camera::unsupported()
    }
    /// Blocks until no camera has a file to close or delete, or `limit`.
    fn wait_idle(&self, limit: Duration) {
        slack_camera::wait_idle(limit);
    }
    /// Free space where `store` writes; `None` where it cannot be read.
    fn free_bytes(&self, store: &RecordingStore) -> Option<u64> {
        store.free_bytes()
    }
}

/// Devices for the demo and tests: a [`FakeMicrophone`] and a [`FakeCamera`], no prompt,
/// nothing opened.
#[derive(Default)]
pub struct FakeDevices {
    mic: FakeMicrophone,
    camera: FakeCamera,
    refused: Vec<(RecordKind, MicPermission)>,
}

impl FakeDevices {
    pub fn new(mic: FakeMicrophone) -> Self {
        FakeDevices {
            mic,
            ..FakeDevices::default()
        }
    }

    pub fn with_camera(mut self, camera: FakeCamera) -> Self {
        self.camera = camera;
        self
    }

    /// The permission for `kind` is `answer`, already given; `Undetermined` is a prompt nobody
    /// answers.
    pub fn refuse(mut self, kind: RecordKind, answer: MicPermission) -> Self {
        self.refused.push((kind, answer));
        self
    }
}

impl Devices for FakeDevices {
    fn permission(&self, kind: RecordKind) -> MicPermission {
        let refused = self.refused.iter().find(|(of, _)| *of == kind);
        refused.map_or(MicPermission::Granted, |(_, answer)| *answer)
    }

    fn request(&self, kind: RecordKind, done: Box<dyn FnOnce(MicPermission) + Send>) {
        match self.permission(kind) {
            MicPermission::Undetermined => {}
            answer => done(answer),
        }
    }

    fn open_settings(&self, _: RecordKind) {}

    fn mic(&self, path: &Path) -> Box<dyn MicCapture> {
        // A fake microphone writes a WAV whatever the path says.
        let recorder = Recorder::to_file(path).fake(self.mic.clone());
        Box::new(RecorderMic::new(recorder, "wav"))
    }

    fn camera(&self) -> Box<dyn CameraCapture> {
        self.camera.build()
    }

    fn wait_idle(&self, limit: Duration) {
        self.camera.wait_idle(limit);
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
