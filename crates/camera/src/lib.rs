//! Records the camera and microphone to a `.mov`. Knows nothing of Rune or `slack-core`.

#[cfg(target_os = "macos")]
mod macos;
mod open;
mod session;

#[cfg(target_os = "macos")]
pub use macos::PixelHandle;
pub use open::OpenCaptures;
pub use session::{Camera, Events};

use std::path::{Path, PathBuf};
use std::time::Duration;

/// How long a file may take to close before the camera is let go anyway.
pub const FINISH_DEADLINE: Duration = Duration::from_secs(5);

/// Where the device ends the file by itself.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Limits {
    pub max_seconds: f64,
    pub min_free_bytes: u64,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_seconds: 300.0,
            min_free_bytes: 100_000_000,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum CameraState {
    /// Not started, or cancelled: there is no file.
    Idle,
    Starting,
    Recording,
    /// The file is closing.
    Finishing,
    Done {
        path: PathBuf,
        duration: f64,
    },
    /// Ended early. The file holds what was recorded.
    Interrupted {
        path: PathBuf,
        duration: f64,
    },
    /// Nothing was recorded.
    Failed(CameraError),
}

/// The shown text leaves the system's detail out: it can hold a path.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CameraError {
    #[error("no camera is connected")]
    NoCamera,
    #[error("no microphone is connected")]
    NoMicrophone,
    #[error("this build cannot ask for the camera")]
    MissingUsageString,
    #[error("the camera could not start")]
    Start(String),
    #[error("the video could not be saved")]
    Save(String),
    #[error("video recording is not supported here")]
    Unsupported,
}

/// Why the device closed the file, as far as the backend knows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FinishReason {
    /// `Backend::finish` was called.
    Asked,
    /// `Limits::max_seconds` was reached.
    Limit,
    /// Anything else: the disk, the device, the system.
    Other,
}

/// A preview picture.
pub enum Frame {
    /// Tightly packed rows, 4 bytes a pixel.
    Bgra { w: u32, h: u32, data: Vec<u8> },
    /// A camera frame, not copied. Holding many of them makes the camera drop frames.
    #[cfg(target_os = "macos")]
    Pixels(PixelHandle),
}

pub type FrameSink = Box<dyn FnMut(Frame) + Send>;

/// One recording. Dropping it while recording stops and keeps the file.
pub trait CameraCapture {
    /// `path` must not exist yet. A second start does nothing.
    fn start(&self, path: &Path, limits: Limits, sink: FrameSink);
    /// Returns at once. The state is `Finishing` until the file is closed. Before the recording
    /// started this is `cancel`.
    fn stop(&self);
    /// Ends in `Idle` with the file deleted. Returns at once.
    fn cancel(&self);
    /// Blocks until nothing is open any more, or `limit`. True when it ended, well or not.
    fn wait_finished(&self, limit: Duration) -> bool;
    fn state(&self) -> CameraState;
    /// Seconds recorded: running, then frozen at the stop, then the file's own length.
    fn elapsed(&self) -> f64;
    /// Called on any thread when the state changed by itself. Set it before `start`.
    fn set_waker(&self, waker: Box<dyn Fn() + Send + Sync>);
    /// Moves a fake camera's clock.
    fn tick(&self, _clock: f64) {}
}

/// The device behind a `Camera`. Calls come one at a time, on any thread, with no lock held, and
/// should return at once. Any of them may report through `Events` before it returns.
pub trait Backend: Send {
    /// Reports `started`, or `failed`.
    fn open(&mut self, path: &Path, limits: Limits, sink: FrameSink, events: Events);
    /// Asks the file to close. Answered by `finished` or `failed`, also when `open` had not
    /// started recording yet.
    fn finish(&mut self);
    /// Stops the session: the light goes off. The last call; the backend is dropped after it.
    fn shutdown(&mut self);
}

/// Waits until no capture of this process has a file to close or delete, cancelled and dropped
/// ones included. False when `limit` passed first. A capture still recording counts as open.
pub fn wait_idle(limit: Duration) -> bool {
    OpenCaptures::process().wait_idle(limit)
}

/// This system's camera. `start` turns it on: never call that in a test.
#[cfg(target_os = "macos")]
pub fn system() -> Box<dyn CameraCapture> {
    Box::new(Camera::new(Box::<macos::MacBackend>::default()))
}

/// This system's camera: none yet.
#[cfg(not(target_os = "macos"))]
pub fn system() -> Box<dyn CameraCapture> {
    unsupported()
}

/// A camera whose start ends in `Failed(Unsupported)`.
pub fn unsupported() -> Box<dyn CameraCapture> {
    struct Nothing;
    impl Backend for Nothing {
        fn open(&mut self, _: &Path, _: Limits, _: FrameSink, events: Events) {
            events.failed(CameraError::Unsupported);
        }
        fn finish(&mut self) {}
        fn shutdown(&mut self) {}
    }
    Box::new(Camera::new(Box::new(Nothing)))
}
