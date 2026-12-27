//! The camera of the demo and of tests: `slack_camera`'s own state machine over a scripted
//! backend. It draws a figure, moves by the app's clock and writes the demo's video.

use slack_camera::{
    Backend, Camera, CameraCapture, CameraError, CameraState, Events, FINISH_DEADLINE,
    FinishReason, Frame, FrameSink, Limits, OpenCaptures,
};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

const W: u32 = 160;
const H: u32 = 90;

/// A handle on every camera built from it.
#[derive(Clone, Default)]
pub struct FakeCamera(Arc<Mutex<Script>>);

#[derive(Default)]
struct Script {
    deadline: Option<Duration>,
    /// What the next open or finish answers.
    error: Option<CameraError>,
    hold_start: bool,
    hold: bool,
    held: Vec<Arc<Mutex<Take>>>,
    /// The capture that is open.
    current: Option<Arc<Mutex<Take>>>,
    built: usize,
    released: usize,
    waits: usize,
    /// Its own count: a wait sees no camera of another handle.
    open: OpenCaptures,
}

/// One capture.
#[derive(Default)]
struct Take {
    path: PathBuf,
    max_seconds: f64,
    events: Option<Events>,
    /// Missing while it draws.
    sink: Option<FrameSink>,
    /// The clock at the first tick.
    since: Option<f64>,
    seconds: f64,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl FakeCamera {
    /// How long a file may take to close, instead of [`FINISH_DEADLINE`].
    pub fn with_deadline(self, deadline: Duration) -> Self {
        lock(&self.0).deadline = Some(deadline);
        self
    }

    /// From now on a start is never answered.
    pub fn hold_start(&self) {
        lock(&self.0).hold_start = true;
    }

    /// From now on a file closes only at [`FakeCamera::release_finish`], or never.
    pub fn hold_finish(&self) {
        lock(&self.0).hold = true;
    }

    /// Closes the files that wait, and holds no more.
    pub fn release_finish(&self) {
        let held = {
            let mut script = lock(&self.0);
            script.hold = false;
            std::mem::take(&mut script.held)
        };
        for take in held {
            self.close(&take);
        }
    }

    /// A file waits for [`FakeCamera::release_finish`].
    pub fn holds_a_file(&self) -> bool {
        !lock(&self.0).held.is_empty()
    }

    /// The next start fails with `error`. While one records, its file is lost with `error` when
    /// it closes.
    pub fn fail(&self, error: CameraError) {
        lock(&self.0).error = Some(error);
    }

    /// The device closes the file by itself, `seconds` long: at its limit, or for want of space.
    pub fn end(&self, reason: FinishReason, seconds: f64) {
        self.report(|events| events.finished(reason, seconds, Ok(())));
    }

    /// The device goes away.
    pub fn interrupt(&self) {
        self.report(Events::interrupted);
    }

    /// Cameras made, whether started or not.
    pub fn built(&self) -> usize {
        lock(&self.0).built
    }

    /// Cameras whose device was let go.
    pub fn released(&self) -> usize {
        lock(&self.0).released
    }

    /// Waits begun for a file to close or a camera to go.
    pub fn waits(&self) -> usize {
        lock(&self.0).waits
    }

    pub(super) fn wait_idle(&self, limit: Duration) {
        let open = {
            let mut script = lock(&self.0);
            script.waits += 1;
            script.open.clone()
        };
        open.wait_idle(limit);
    }

    pub(super) fn build(&self) -> Box<dyn CameraCapture> {
        let mut script = lock(&self.0);
        script.built += 1;
        let deadline = script.deadline.unwrap_or(FINISH_DEADLINE);
        let take = Arc::default();
        let device = FakeDevice {
            script: self.clone(),
            take: Arc::clone(&take),
        };
        Box::new(FakeCapture {
            camera: Camera::with_deadline(Box::new(device), deadline).counted_in(&script.open),
            take,
            script: self.clone(),
        })
    }

    /// Reports for the open capture with no lock held: the answer may come back here.
    fn report(&self, say: impl FnOnce(&Events)) {
        let take = lock(&self.0).current.clone();
        let events = take.and_then(|take| lock(&take).events.clone());
        if let Some(events) = events {
            say(&events);
        }
    }

    fn close(&self, take: &Mutex<Take>) {
        let error = lock(&self.0).error.take();
        let (events, seconds, path) = {
            let take = lock(take);
            (take.events.clone(), take.seconds, take.path.clone())
        };
        let Some(events) = events else {
            return;
        };
        match error {
            Some(error) => {
                let _ = std::fs::remove_file(path);
                events.finished(FinishReason::Other, 0.0, Err(error));
            }
            None => events.finished(FinishReason::Asked, seconds, Ok(())),
        }
    }
}

struct FakeDevice {
    script: FakeCamera,
    take: Arc<Mutex<Take>>,
}

impl Backend for FakeDevice {
    /// The whole video is there from the start, as a real file has its first fragments.
    fn open(&mut self, path: &Path, limits: Limits, sink: FrameSink, events: Events) {
        *lock(&self.take) = Take {
            path: path.to_path_buf(),
            max_seconds: limits.max_seconds,
            events: Some(events.clone()),
            sink: Some(sink),
            ..Take::default()
        };
        let (error, held) = {
            let mut script = lock(&self.script.0);
            script.current = Some(self.take.clone());
            (script.error.take(), script.hold_start)
        };
        let written = || {
            std::fs::write(path, slack_core::demo_video())
                .map_err(|e| CameraError::Start(e.to_string()))
        };
        match error.map_or_else(written, Err) {
            Ok(()) if held => {}
            Ok(()) => events.started(),
            Err(error) => events.failed(error),
        }
    }

    fn finish(&mut self) {
        {
            let mut script = lock(&self.script.0);
            if script.hold {
                script.held.push(self.take.clone());
                return;
            }
        }
        self.script.close(&self.take);
    }

    fn shutdown(&mut self) {}
}

impl Drop for FakeDevice {
    fn drop(&mut self) {
        let mut script = lock(&self.script.0);
        script.released += 1;
        script.current.take_if(|t| Arc::ptr_eq(t, &self.take));
    }
}

struct FakeCapture {
    camera: Camera,
    take: Arc<Mutex<Take>>,
    script: FakeCamera,
}

impl CameraCapture for FakeCapture {
    fn start(&self, path: &Path, limits: Limits, sink: FrameSink) {
        self.camera.start(path, limits, sink);
    }
    fn stop(&self) {
        self.camera.stop();
    }
    fn cancel(&self) {
        self.camera.cancel();
    }
    fn wait_finished(&self, limit: Duration) -> bool {
        lock(&self.script.0).waits += 1;
        self.camera.wait_finished(limit)
    }
    fn state(&self) -> CameraState {
        self.camera.state()
    }
    /// By the ticks until the file is closed.
    fn elapsed(&self) -> f64 {
        match self.camera.state() {
            CameraState::Recording | CameraState::Finishing => lock(&self.take).seconds,
            _ => self.camera.elapsed(),
        }
    }
    fn set_waker(&self, waker: Box<dyn Fn() + Send + Sync>) {
        self.camera.set_waker(waker);
    }

    /// Draws a picture, and ends the file at its limit.
    fn tick(&self, clock: f64) {
        if self.camera.state() != CameraState::Recording {
            return;
        }
        let (sink, seconds, over) = {
            let mut take = lock(&self.take);
            let since = *take.since.get_or_insert(clock);
            take.seconds = (clock - since).clamp(0.0, take.max_seconds);
            let over = take.seconds >= take.max_seconds;
            (take.sink.take(), take.seconds, over)
        };
        if let Some(mut sink) = sink {
            sink(figure(seconds));
            lock(&self.take).sink = Some(sink);
        }
        let events = lock(&self.take).events.clone();
        if let Some(events) = events.filter(|_| over) {
            events.finished(FinishReason::Limit, seconds, Ok(()));
        }
    }
}

/// A head and shoulders that sway, `seconds` in.
fn figure(seconds: f64) -> Frame {
    const WALL: [u8; 4] = [92, 74, 58, 255];
    const SHIRT: [u8; 4] = [150, 110, 60, 255];
    const SKIN: [u8; 4] = [140, 175, 220, 255];
    let x0 = f64::from(W) / 2.0 + 8.0 * (seconds * 1.5).sin();
    let inside = |x: u32, y: u32, (cy, rx, ry): (f64, f64, f64)| {
        let (dx, dy) = ((f64::from(x) - x0) / rx, (f64::from(y) - cy) / ry);
        dx * dx + dy * dy <= 1.0
    };
    let mut data = Vec::with_capacity((W * H * 4) as usize);
    for y in 0..H {
        for x in 0..W {
            data.extend(if inside(x, y, (36.0, 14.0, 17.0)) {
                SKIN
            } else if inside(x, y, (90.0, 34.0, 32.0)) {
                SHIRT
            } else {
                WALL
            });
        }
    }
    Frame::Bgra { w: W, h: H, data }
}
