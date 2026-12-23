//! What a recording is made with: the microphone and the system behind it, and the fake of both.
//! The real ones are in `crate::microphone`.

use rune::{FakeMicrophone, MicPermission, Recorder, RecorderState, Recording, Waker};
use slack_core::record::{RecordKind, RecordingStore};
use std::path::Path;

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
    /// Free space where `store` writes; `None` where it cannot be read.
    fn free_bytes(&self, store: &RecordingStore) -> Option<u64> {
        store.free_bytes()
    }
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
