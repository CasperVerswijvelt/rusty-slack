//! The state of one recording. `Shared` outlives `Camera` until the file is closed or the deadline
//! passed: a watcher thread, the backend's `Events` and its frame sink hold it. The backend is
//! dropped after `shutdown`, which breaks the circle.
//!
//! The lock is never held while calling the backend, the sink or the waker. A change of state
//! queues the backend's calls under the lock, and `pump` runs them after it is released.

use crate::open::{OpenCaptures, OpenGuard};
use crate::{
    Backend, CameraCapture, CameraError, CameraState, FINISH_DEADLINE, FinishReason, Frame,
    FrameSink, Limits,
};
use std::collections::VecDeque;
use std::io::ErrorKind;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

type Waker = Arc<dyn Fn() + Send + Sync>;

enum Call {
    Open(PathBuf, Limits, FrameSink, Events),
    Finish,
    Shutdown,
}

/// What asked the file to close. The first one counts.
#[derive(Clone, Copy, PartialEq)]
enum Cause {
    Asked,
    Interrupted,
}

enum End {
    Finished(FinishReason, f64, Result<(), CameraError>),
    Failed(CameraError),
    Deadline,
}

struct Inner {
    state: CameraState,
    path: PathBuf,
    /// The file goes, however and whenever the capture ends.
    discard: bool,
    cause: Option<Cause>,
    started: Option<Instant>,
    /// Seconds, once the clock stopped.
    frozen: Option<f64>,
    finish_by: Option<Instant>,
    /// Missing while a call runs, and after `shutdown`.
    backend: Option<Box<dyn Backend>>,
    calls: VecDeque<Call>,
    /// Missing while a frame is delivered, and once the capture is finishing.
    sink: Option<FrameSink>,
    waker: Option<Waker>,
    open: Option<OpenGuard>,
}

impl Inner {
    /// Between `start` and the end.
    fn busy(&self) -> bool {
        use CameraState::*;
        matches!(self.state, Starting | Recording | Finishing)
    }

    fn live(&self) -> bool {
        matches!(self.state, CameraState::Starting | CameraState::Recording)
    }

    fn elapsed(&self) -> f64 {
        self.frozen
            .or_else(|| self.started.map(|at| at.elapsed().as_secs_f64()))
            .unwrap_or(0.0)
    }

    /// False only when there is surely nothing to keep.
    fn has_data(&self) -> bool {
        match std::fs::metadata(&self.path) {
            Ok(meta) => meta.len() > 0,
            Err(e) => e.kind() != ErrorKind::NotFound,
        }
    }

    fn delete_file(&self) {
        // Nothing to do about a failure: a file without its entry goes at the next launch.
        let _ = std::fs::remove_file(&self.path);
    }

    /// The state to end in. `Idle` and `Failed` leave no file.
    fn outcome(&mut self, end: End) -> CameraState {
        if self.discard {
            self.delete_file();
            return match end {
                End::Failed(error) if self.state == CameraState::Starting => {
                    CameraState::Failed(error)
                }
                _ => CameraState::Idle,
            };
        }
        let duration = match end {
            End::Finished(_, seconds, _) if seconds.is_finite() && seconds > 0.0 => seconds,
            _ => self.elapsed(),
        };
        self.frozen = Some(duration);
        let path = self.path.clone();
        if self.has_data() {
            let whole = matches!(
                (&end, self.cause),
                (End::Finished(_, _, Ok(())), Some(Cause::Asked))
                    | (End::Finished(FinishReason::Limit, _, Ok(())), None)
            );
            return if whole {
                CameraState::Done { path, duration }
            } else {
                CameraState::Interrupted { path, duration }
            };
        }
        // Also one that comes late.
        self.discard = true;
        self.delete_file();
        CameraState::Failed(match end {
            End::Finished(_, _, Err(error)) | End::Failed(error) => error,
            _ if self.started.is_none() => CameraError::Start("ended before it started".into()),
            _ => CameraError::Save("nothing was recorded".into()),
        })
    }
}

struct Shared {
    inner: Mutex<Inner>,
    changed: Condvar,
    deadline: Duration,
}

/// Runs foreign code. A panic in it must not cross a system callback or end the watcher.
fn guarded(f: impl FnOnce()) -> bool {
    catch_unwind(AssertUnwindSafe(f)).is_ok()
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Runs the queued backend calls in order. When a call is already running, here or on another
    /// thread, that one's `pump` runs the rest.
    fn pump(&self) {
        loop {
            let (call, mut backend) = {
                let mut inner = self.lock();
                if inner.backend.is_none() {
                    return;
                }
                let Some(call) = inner.calls.pop_front() else {
                    return;
                };
                let Some(backend) = inner.backend.take() else {
                    return;
                };
                (call, backend)
            };
            let failure = match call {
                Call::Open(path, limits, sink, events) => {
                    let ok = guarded(|| backend.open(&path, limits, sink, events));
                    (!ok).then(|| CameraError::Start("the camera code panicked".into()))
                }
                Call::Finish => {
                    let ok = guarded(|| backend.finish());
                    (!ok).then(|| CameraError::Save("the camera code panicked".into()))
                }
                Call::Shutdown => {
                    guarded(|| backend.shutdown());
                    guarded(|| drop(backend));
                    let open = {
                        let mut inner = self.lock();
                        // A slow open may have made the file after the capture ended.
                        if inner.discard {
                            inner.delete_file();
                        }
                        inner.open.take()
                    };
                    drop(open);
                    return;
                }
            };
            self.lock().backend = Some(backend);
            if let Some(error) = failure {
                self.settle(End::Failed(error));
            }
        }
    }

    fn wake(&self) {
        let waker = self.lock().waker.clone();
        if let Some(waker) = waker {
            guarded(|| waker());
        }
    }

    /// Stops the clock and the frames and asks the file to close, once.
    fn finish(&self, cause: Cause) {
        let sink = {
            let mut inner = self.lock();
            if !inner.live() {
                return;
            }
            inner.frozen = Some(inner.elapsed());
            inner.state = CameraState::Finishing;
            inner.cause = Some(cause);
            inner.finish_by = Instant::now().checked_add(self.deadline);
            inner.calls.push_back(Call::Finish);
            inner.sink.take()
        };
        self.changed.notify_all();
        guarded(|| drop(sink));
        self.pump();
    }

    /// Ends the capture. Only the first end counts, but a late one still deletes a discarded file.
    fn settle(&self, end: End) {
        let sink = {
            let mut inner = self.lock();
            if !inner.busy() {
                if inner.discard {
                    inner.delete_file();
                }
                return;
            }
            if matches!(end, End::Failed(_)) && inner.state == CameraState::Starting {
                inner.discard = true;
            }
            inner.state = inner.outcome(end);
            inner.calls.clear();
            inner.calls.push_back(Call::Shutdown);
            inner.sink.take()
        };
        self.changed.notify_all();
        guarded(|| drop(sink));
        self.wake();
        self.pump();
    }

    fn frame(&self, frame: Frame) {
        // No sink: finishing, or the previous frame is still being delivered. Drop this one.
        let Some(mut sink) = self.lock().sink.take() else {
            return;
        };
        let ok = guarded(|| sink(frame));
        let rest = {
            let mut inner = self.lock();
            if ok && inner.live() {
                inner.sink = Some(sink);
                None
            } else {
                Some(sink)
            }
        };
        guarded(|| drop(rest));
    }

    /// Lives as long as the capture, so the deadline needs no other thread.
    fn watch(&self) {
        let mut inner = self.lock();
        while inner.busy() {
            let left = inner
                .finish_by
                .map(|by| by.saturating_duration_since(Instant::now()));
            inner = match left {
                None => self
                    .changed
                    .wait(inner)
                    .unwrap_or_else(PoisonError::into_inner),
                Some(Duration::ZERO) => {
                    drop(inner);
                    self.settle(End::Deadline);
                    return;
                }
                Some(left) => {
                    self.changed
                        .wait_timeout(inner, left)
                        .unwrap_or_else(PoisonError::into_inner)
                        .0
                }
            };
        }
    }
}

/// How a backend reports. Any thread; what comes after the end is ignored.
#[derive(Clone)]
pub struct Events(Arc<Shared>);

impl Events {
    /// The file is being written.
    pub fn started(&self) {
        {
            let mut inner = self.0.lock();
            if inner.state != CameraState::Starting {
                return;
            }
            inner.state = CameraState::Recording;
            inner.started = Some(Instant::now());
        }
        self.0.wake();
    }

    /// The capture is over and no `finished` follows. For trouble while recording use
    /// `interrupted`, so the file gets closed.
    pub fn failed(&self, error: CameraError) {
        self.0.settle(End::Failed(error));
    }

    /// The file is closed. `Ok` when it is complete, even if the device also gave an error.
    pub fn finished(&self, reason: FinishReason, duration: f64, result: Result<(), CameraError>) {
        self.0.settle(End::Finished(reason, duration, result));
    }

    /// The device went away or was taken. The file still has to close: `Backend::finish` follows.
    pub fn interrupted(&self) {
        self.0.finish(Cause::Interrupted);
        self.0.wake();
    }
}

/// A recording over a `Backend`.
pub struct Camera {
    shared: Arc<Shared>,
    all: OpenCaptures,
}

impl Camera {
    pub fn new(backend: Box<dyn Backend>) -> Self {
        Self::with_deadline(backend, FINISH_DEADLINE)
    }

    /// `deadline` is how long the file may take to close.
    pub fn with_deadline(backend: Box<dyn Backend>, deadline: Duration) -> Self {
        Self {
            shared: Arc::new(Shared {
                inner: Mutex::new(Inner {
                    state: CameraState::Idle,
                    path: PathBuf::new(),
                    discard: false,
                    cause: None,
                    started: None,
                    frozen: None,
                    finish_by: None,
                    backend: Some(backend),
                    calls: VecDeque::new(),
                    sink: None,
                    waker: None,
                    open: None,
                }),
                changed: Condvar::new(),
                deadline,
            }),
            all: OpenCaptures::process().clone(),
        }
    }

    /// Counts in `all` instead of the process, for tests.
    pub fn counted_in(mut self, all: &OpenCaptures) -> Self {
        self.all = all.clone();
        self
    }
}

impl CameraCapture for Camera {
    fn start(&self, path: &Path, limits: Limits, sink: FrameSink) {
        let refused = {
            let mut inner = self.shared.lock();
            // A path means it was started and cancelled.
            if inner.state != CameraState::Idle || !inner.path.as_os_str().is_empty() {
                return;
            }
            let watcher = self.shared.clone();
            let error = if std::fs::symlink_metadata(path).is_ok() {
                Some("the file already exists")
            } else {
                inner.path = path.to_path_buf();
                inner.state = CameraState::Starting;
                std::thread::Builder::new()
                    .name("camera-watch".into())
                    .spawn(move || watcher.watch())
                    .err()
                    .map(|_| "no thread")
            };
            if let Some(error) = error {
                inner.state = CameraState::Failed(CameraError::Start(error.into()));
            } else {
                inner.open = Some(self.all.enter());
                inner.sink = Some(sink);
                let frames = self.shared.clone();
                inner.calls.push_back(Call::Open(
                    path.to_path_buf(),
                    limits,
                    Box::new(move |frame| frames.frame(frame)),
                    Events(self.shared.clone()),
                ));
            }
            error.is_some()
        };
        if refused {
            self.shared.wake();
        } else {
            self.shared.pump();
        }
    }

    fn stop(&self) {
        {
            let mut inner = self.shared.lock();
            if inner.state == CameraState::Starting {
                inner.discard = true;
            }
        }
        self.shared.finish(Cause::Asked);
    }

    fn cancel(&self) {
        {
            let mut inner = self.shared.lock();
            // Never started, or the path was somebody else's file.
            if inner.path.as_os_str().is_empty() {
                return;
            }
            inner.discard = true;
            if !inner.busy() {
                inner.delete_file();
                inner.state = CameraState::Idle;
            }
        }
        self.shared.finish(Cause::Asked);
    }

    fn wait_finished(&self, limit: Duration) -> bool {
        let inner = self.shared.lock();
        let (inner, _) = self
            .shared
            .changed
            .wait_timeout_while(inner, limit, |inner| inner.busy())
            .unwrap_or_else(PoisonError::into_inner);
        !inner.busy()
    }

    fn state(&self) -> CameraState {
        self.shared.lock().state.clone()
    }

    fn elapsed(&self) -> f64 {
        self.shared.lock().elapsed()
    }

    fn set_waker(&self, waker: Box<dyn Fn() + Send + Sync>) {
        let old = self.shared.lock().waker.replace(Arc::from(waker));
        guarded(|| drop(old));
    }
}

impl Drop for Camera {
    fn drop(&mut self) {
        let waker = self.shared.lock().waker.take();
        guarded(|| drop(waker));
        self.stop();
    }
}

/// Events of a capture that waits to start, and a wait for its end.
#[cfg(all(test, target_os = "macos"))]
pub(crate) fn test_events() -> (Events, impl Fn() -> bool) {
    struct Silent;
    impl Backend for Silent {
        fn open(&mut self, _: &Path, _: Limits, _: FrameSink, _: Events) {}
        fn finish(&mut self) {}
        fn shutdown(&mut self) {}
    }
    let camera = Camera::new(Box::new(Silent)).counted_in(&OpenCaptures::default());
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("queue.mov");
    camera.start(&path, Limits::new(300.0), Box::new(|_| {}));
    let events = Events(camera.shared.clone());
    (events, move || {
        let _tmp = &tmp;
        camera.wait_finished(Duration::from_secs(30))
    })
}
