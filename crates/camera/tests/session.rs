//! The state machine over a scripted backend: no device, no network, temp files only.

use slack_camera::*;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

const LONG: Duration = Duration::from_secs(30);
const SHORT: Duration = Duration::from_millis(50);

type Hook = Box<dyn FnMut(&Events) + Send>;

/// What the test sees of the backend, and how the backend reacts.
#[derive(Default)]
struct Script {
    calls: Vec<&'static str>,
    events: Option<Events>,
    sink: Option<FrameSink>,
    dropped: bool,
}

#[derive(Default)]
struct Hooks {
    open: Option<Hook>,
    finish: Option<Hook>,
    shutdown: Option<Hook>,
}

struct Scripted {
    script: Arc<Mutex<Script>>,
    hooks: Hooks,
    events: Option<Events>,
}

impl Scripted {
    fn call(&mut self, name: &'static str) {
        self.script.lock().unwrap().calls.push(name);
        let hook = match name {
            "open" => &mut self.hooks.open,
            "finish" => &mut self.hooks.finish,
            _ => &mut self.hooks.shutdown,
        };
        if let (Some(hook), Some(events)) = (hook, &self.events) {
            hook(events);
        }
    }
}

impl Backend for Scripted {
    fn open(&mut self, _: &Path, _: Limits, sink: FrameSink, events: Events) {
        self.events = Some(events.clone());
        {
            let mut script = self.script.lock().unwrap();
            script.events = Some(events);
            script.sink = Some(sink);
        }
        self.call("open");
    }
    fn finish(&mut self) {
        self.call("finish");
    }
    fn shutdown(&mut self) {
        self.call("shutdown");
    }
}

impl Drop for Scripted {
    fn drop(&mut self) {
        self.script.lock().unwrap().dropped = true;
    }
}

struct Rig {
    camera: Option<Camera>,
    script: Arc<Mutex<Script>>,
    open: OpenCaptures,
    frames: Arc<AtomicUsize>,
    dir: PathBuf,
}

impl Rig {
    fn new(deadline: Duration, hooks: Hooks) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("slack-camera-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let script = Arc::new(Mutex::new(Script::default()));
        let open = OpenCaptures::default();
        let backend = Scripted {
            script: script.clone(),
            hooks,
            events: None,
        };
        let camera = Camera::with_deadline(Box::new(backend), deadline).counted_in(&open);
        Self {
            camera: Some(camera),
            script,
            open,
            frames: Arc::default(),
            dir,
        }
    }

    fn starting(deadline: Duration) -> Self {
        let rig = Self::new(deadline, Hooks::default());
        rig.start();
        rig
    }

    /// Started, with data in the file.
    fn recording(deadline: Duration) -> Self {
        let rig = Self::starting(deadline);
        rig.write();
        rig.events().started();
        assert_eq!(rig.state(), CameraState::Recording);
        rig
    }

    fn start(&self) {
        let frames = self.frames.clone();
        self.camera().start(
            &self.path(),
            Limits::new(300.0),
            Box::new(move |_| {
                frames.fetch_add(1, Ordering::SeqCst);
            }),
        );
    }

    fn camera(&self) -> &Camera {
        self.camera.as_ref().unwrap()
    }
    fn state(&self) -> CameraState {
        self.camera().state()
    }
    fn path(&self) -> PathBuf {
        self.dir.join("clip.mov")
    }
    fn write(&self) {
        std::fs::write(self.path(), b"video").unwrap();
    }
    fn events(&self) -> Events {
        self.script.lock().unwrap().events.clone().unwrap()
    }
    fn calls(&self) -> Vec<&'static str> {
        self.script.lock().unwrap().calls.clone()
    }
    /// The session is off, the backend gone and the capture no longer counted.
    fn assert_released(&self) {
        assert!(self.open.wait_idle(LONG));
        let script = self.script.lock().unwrap();
        assert_eq!(script.calls.iter().filter(|c| **c == "shutdown").count(), 1);
        assert_eq!(script.calls.last(), Some(&"shutdown"));
        assert!(script.dropped);
    }
    fn done(&self, duration: f64) -> CameraState {
        let path = self.path();
        CameraState::Done { path, duration }
    }
    fn interrupted(&self, duration: f64) -> CameraState {
        let path = self.path();
        CameraState::Interrupted { path, duration }
    }
}

impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn hook(f: impl FnMut(&Events) + Send + 'static) -> Option<Hook> {
    Some(Box::new(f))
}

fn picture() -> Frame {
    let data = vec![0; 4];
    Frame::Bgra { w: 1, h: 1, data }
}

#[test]
fn stop_reaches_done_after_finishing() {
    let rig = Rig::recording(LONG);
    rig.camera().stop();
    rig.camera().stop();
    assert_eq!(rig.state(), CameraState::Finishing);
    assert_eq!(rig.calls(), ["open", "finish"]);
    assert!(!rig.camera().wait_finished(Duration::ZERO));
    assert!(!rig.open.wait_idle(Duration::ZERO));

    rig.events().finished(FinishReason::Asked, 2.5, Ok(()));
    assert_eq!(rig.state(), rig.done(2.5));
    assert_eq!(rig.calls(), ["open", "finish", "shutdown"]);
    rig.assert_released();

    // What comes after the end is ignored.
    rig.events().started();
    rig.events().interrupted();
    rig.events().failed(CameraError::NoCamera);
    assert_eq!(rig.state(), rig.done(2.5));
    assert_eq!(rig.calls().len(), 3);
}

#[test]
fn a_finish_that_never_answers_stops_the_session_at_the_deadline() {
    let rig = Rig::recording(SHORT);
    rig.camera().stop();
    assert!(rig.camera().wait_finished(LONG));
    assert!(matches!(rig.state(), CameraState::Interrupted { .. }));
    rig.assert_released();
    assert!(rig.path().exists());

    let rig = Rig::recording(SHORT);
    std::fs::write(rig.path(), b"").unwrap();
    rig.camera().stop();
    assert!(rig.camera().wait_finished(LONG));
    assert!(matches!(
        rig.state(),
        CameraState::Failed(CameraError::Save(_))
    ));
    rig.assert_released();
}

#[test]
fn the_deadline_holds_with_nobody_waiting() {
    let rig = Rig::new(SHORT, Hooks::default());
    let (tx, rx) = mpsc::channel();
    rig.start();
    rig.write();
    rig.events().started();
    rig.camera().set_waker(Box::new(move || {
        let _ = tx.send(());
    }));
    rig.camera().stop();
    rx.recv_timeout(LONG).unwrap();
    assert!(matches!(rig.state(), CameraState::Interrupted { .. }));
}

#[test]
fn an_error_marked_successfully_finished_is_done() {
    // The user's stop came first, so the device's own trouble changes nothing.
    let rig = Rig::recording(LONG);
    rig.camera().stop();
    rig.events().interrupted();
    rig.events().finished(FinishReason::Other, 3.0, Ok(()));
    assert_eq!(rig.state(), rig.done(3.0));
}

#[test]
fn a_file_the_limit_ended_is_done() {
    let rig = Rig::recording(LONG);
    rig.events().finished(FinishReason::Limit, 300.0, Ok(()));
    assert_eq!(rig.state(), rig.done(300.0));
    assert_eq!(rig.calls(), ["open", "shutdown"]);
    rig.assert_released();
}

#[test]
fn a_file_nobody_asked_to_end_is_interrupted() {
    for reason in [FinishReason::Other, FinishReason::Asked] {
        let rig = Rig::recording(LONG);
        rig.events().finished(reason, 4.0, Ok(()));
        assert_eq!(rig.state(), rig.interrupted(4.0));
        rig.assert_released();
    }
}

#[test]
fn an_unfinished_file_with_data_is_kept_and_an_empty_one_is_the_error() {
    let error = CameraError::Save("disk".into());
    let rig = Rig::recording(LONG);
    rig.camera().stop();
    rig.events()
        .finished(FinishReason::Asked, 4.0, Err(error.clone()));
    assert_eq!(rig.state(), rig.interrupted(4.0));
    assert!(rig.path().exists());

    let rig = Rig::recording(LONG);
    std::fs::write(rig.path(), b"").unwrap();
    rig.camera().stop();
    rig.events()
        .finished(FinishReason::Asked, 0.0, Err(error.clone()));
    assert_eq!(rig.state(), CameraState::Failed(error));
    assert!(!rig.path().exists());
    // Written after the end: nobody knows of it, so it goes.
    rig.write();
    rig.events().finished(FinishReason::Asked, 4.0, Ok(()));
    assert!(!rig.path().exists());
}

#[test]
fn an_interruption_ends_only_when_the_file_is_closed() {
    let rig = Rig::recording(LONG);
    rig.events().interrupted();
    assert_eq!(rig.state(), CameraState::Finishing);
    assert_eq!(rig.calls(), ["open", "finish"]);
    // A stop now does not make it a whole recording.
    rig.camera().stop();
    rig.events().finished(FinishReason::Asked, 1.5, Ok(()));
    assert_eq!(rig.state(), rig.interrupted(1.5));
    rig.assert_released();

    let rig = Rig::recording(SHORT);
    rig.events().interrupted();
    assert!(rig.camera().wait_finished(LONG));
    assert!(matches!(rig.state(), CameraState::Interrupted { .. }));
    rig.assert_released();
}

#[test]
fn cancel_deletes_the_file() {
    let rig = Rig::recording(LONG);
    rig.camera().cancel();
    assert_eq!(rig.state(), CameraState::Finishing);
    rig.events().finished(FinishReason::Asked, 2.0, Ok(()));
    assert_eq!(rig.state(), CameraState::Idle);
    assert!(!rig.path().exists());
    rig.assert_released();

    // Also after a stop, and after the end.
    let rig = Rig::recording(LONG);
    rig.camera().stop();
    rig.camera().cancel();
    rig.events().finished(FinishReason::Asked, 2.0, Ok(()));
    assert_eq!(rig.state(), CameraState::Idle);
    assert!(!rig.path().exists());

    let rig = Rig::recording(LONG);
    rig.events().finished(FinishReason::Limit, 2.0, Ok(()));
    rig.camera().cancel();
    assert_eq!(rig.state(), CameraState::Idle);
    assert!(!rig.path().exists());
}

#[test]
fn a_cancelled_and_dropped_capture_still_deletes_on_a_late_finish() {
    let mut rig = Rig::recording(LONG);
    rig.camera().cancel();
    rig.camera = None;
    assert!(!rig.open.wait_idle(Duration::ZERO));
    assert!(!rig.script.lock().unwrap().dropped);
    let events = rig.events();
    let closer = std::thread::spawn(move || events.finished(FinishReason::Asked, 2.0, Ok(())));
    rig.assert_released();
    assert!(!rig.path().exists());
    closer.join().unwrap();

    // Later than the deadline: the file goes again.
    let mut rig = Rig::recording(SHORT);
    rig.camera().cancel();
    rig.camera = None;
    rig.assert_released();
    assert!(!rig.path().exists());
    rig.write();
    rig.events().finished(FinishReason::Asked, 2.0, Ok(()));
    assert!(!rig.path().exists());
}

#[test]
fn stop_while_starting_abandons_the_start() {
    let mut dropped = Rig::starting(LONG);
    dropped.camera = None;
    let stopped = Rig::starting(LONG);
    stopped.camera().stop();
    for rig in [dropped, stopped] {
        assert_eq!(rig.calls(), ["open", "finish"]);
        rig.write();
        rig.events().started();
        rig.events().finished(FinishReason::Asked, 0.2, Ok(()));
        assert!(!rig.path().exists());
        rig.assert_released();
        if rig.camera.is_some() {
            assert_eq!(rig.state(), CameraState::Idle);
        }
    }
}

#[test]
fn a_failed_start_leaves_no_file() {
    let rig = Rig::starting(LONG);
    rig.write();
    rig.events().failed(CameraError::NoCamera);
    assert_eq!(rig.state(), CameraState::Failed(CameraError::NoCamera));
    assert!(!rig.path().exists());
    rig.assert_released();
}

#[test]
fn drop_releases_and_keeps_a_finished_file() {
    let mut rig = Rig::recording(LONG);
    rig.camera = None;
    assert_eq!(rig.calls(), ["open", "finish"]);
    rig.events().finished(FinishReason::Asked, 2.0, Ok(()));
    rig.assert_released();
    assert!(rig.path().exists());

    let mut rig = Rig::recording(SHORT);
    rig.camera = None;
    rig.assert_released();
    assert!(rig.path().exists());
}

#[test]
fn no_frame_arrives_after_stop() {
    let end: [fn(&Camera); 2] = [Camera::stop, Camera::cancel];
    for end in end {
        let rig = Rig::recording(LONG);
        let mut sink = rig.script.lock().unwrap().sink.take().unwrap();
        sink(picture());
        assert_eq!(rig.frames.load(Ordering::SeqCst), 1);
        end(rig.camera());
        sink(picture());
        rig.events().finished(FinishReason::Asked, 1.0, Ok(()));
        sink(picture());
        assert_eq!(rig.frames.load(Ordering::SeqCst), 1);
    }
}

#[test]
fn elapsed_counts_from_started_and_freezes_at_stop() {
    let rig = Rig::starting(LONG);
    assert_eq!(rig.camera().elapsed(), 0.0);
    rig.write();
    rig.events().started();
    let until = Instant::now() + LONG;
    while rig.camera().elapsed() < 0.01 {
        assert!(Instant::now() < until);
        std::thread::yield_now();
    }
    rig.camera().stop();
    let frozen = rig.camera().elapsed();
    std::thread::sleep(Duration::from_millis(5));
    assert_eq!(rig.camera().elapsed(), frozen);
    rig.events().finished(FinishReason::Asked, 7.0, Ok(()));
    assert_eq!(rig.camera().elapsed(), 7.0);

    // A length the device could not tell.
    let rig = Rig::recording(LONG);
    rig.camera().stop();
    let frozen = rig.camera().elapsed();
    rig.events().finished(FinishReason::Asked, f64::NAN, Ok(()));
    assert_eq!(rig.state(), rig.done(frozen));
}

/// Everything answers inside the call, and the waker and sink call back into the camera.
#[test]
fn callbacks_may_come_back_in() {
    let hooks = Hooks {
        open: hook(Events::started),
        finish: hook(|e| e.finished(FinishReason::Asked, 1.0, Ok(()))),
        shutdown: hook(|e| e.finished(FinishReason::Asked, 9.0, Ok(()))),
    };
    let (tx, rx) = mpsc::channel();
    // On a thread, so a deadlock fails instead of hanging.
    std::thread::spawn(move || {
        let mut rig = Rig::new(LONG, hooks);
        let camera = Arc::new(rig.camera.take().unwrap());
        let (weak, seen) = (Arc::downgrade(&camera), Arc::new(Mutex::new(Vec::new())));
        let states = seen.clone();
        camera.set_waker(Box::new(move || {
            if let Some(camera) = weak.upgrade() {
                states.lock().unwrap().push(camera.state());
                camera.stop();
            }
        }));
        let weak = Arc::downgrade(&camera);
        camera.start(
            &rig.path(),
            Limits::new(300.0),
            Box::new(move |_| {
                if let Some(camera) = weak.upgrade() {
                    camera.stop();
                }
            }),
        );
        assert!(camera.wait_finished(LONG));
        rig.assert_released();
        let first = seen.lock().unwrap().first().cloned();
        tx.send((first, rig.calls())).unwrap();
    });
    let (first, calls) = rx.recv_timeout(LONG).unwrap();
    assert_eq!(first, Some(CameraState::Recording));
    assert_eq!(calls, ["open", "finish", "shutdown"]);
}

#[test]
fn a_sink_may_stop_the_camera() {
    let mut rig = Rig::new(LONG, Hooks::default());
    let camera = Arc::new(rig.camera.take().unwrap());
    let weak = Arc::downgrade(&camera);
    camera.start(
        &rig.path(),
        Limits::new(300.0),
        Box::new(move |_| weak.upgrade().unwrap().stop()),
    );
    rig.write();
    rig.events().started();
    let mut sink = rig.script.lock().unwrap().sink.take().unwrap();
    sink(picture());
    assert_eq!(camera.state(), CameraState::Finishing);
    rig.events().finished(FinishReason::Asked, 1.0, Ok(()));
    rig.assert_released();
}

#[test]
fn a_panic_does_not_wedge_the_end() {
    let boom = || hook(|_| panic!("scripted"));
    let hooks = [
        Hooks {
            open: boom(),
            ..Hooks::default()
        },
        Hooks {
            finish: boom(),
            ..Hooks::default()
        },
        Hooks {
            finish: hook(|e| e.finished(FinishReason::Asked, 1.0, Ok(()))),
            shutdown: boom(),
            ..Hooks::default()
        },
    ];
    for hooks in hooks {
        let rig = Rig::new(LONG, hooks);
        rig.camera().set_waker(Box::new(|| panic!("scripted")));
        rig.start();
        rig.write();
        rig.events().started();
        rig.camera().stop();
        assert!(rig.camera().wait_finished(LONG));
        rig.assert_released();
    }
}

#[test]
fn a_backend_that_hangs_does_not_hold_the_state() {
    let (release, gate) = mpsc::channel::<()>();
    let hooks = Hooks {
        finish: hook(move |_| {
            let _ = gate.recv();
        }),
        ..Hooks::default()
    };
    let rig = Rig::new(SHORT, hooks);
    rig.start();
    rig.write();
    rig.events().started();
    let events = rig.events();
    let stuck = std::thread::spawn(move || events.interrupted());
    let until = Instant::now() + LONG;
    while rig.state() == CameraState::Recording {
        assert!(Instant::now() < until);
        std::thread::yield_now();
    }
    assert!(rig.camera().wait_finished(LONG));
    assert!(matches!(rig.state(), CameraState::Interrupted { .. }));
    assert!(!rig.open.wait_idle(Duration::ZERO));
    // The light goes off as soon as the call returns.
    release.send(()).unwrap();
    rig.assert_released();
    stuck.join().unwrap();
}

#[test]
fn a_file_already_there_is_never_touched() {
    let rig = Rig::new(LONG, Hooks::default());
    rig.write();
    rig.start();
    assert!(matches!(
        rig.state(),
        CameraState::Failed(CameraError::Start(_))
    ));
    rig.camera().cancel();
    assert!(rig.path().exists());
    assert!(rig.calls().is_empty());
}

#[test]
fn an_unsupported_system_says_so() {
    let dir = std::env::temp_dir();
    // The Mac's `system` is the real camera.
    #[cfg(target_os = "macos")]
    let cameras = [unsupported()];
    #[cfg(not(target_os = "macos"))]
    let cameras = [system(), unsupported()];
    for camera in cameras {
        assert!(camera.wait_finished(Duration::ZERO));
        camera.start(
            &dir.join(format!("slack-camera-none-{}.mov", std::process::id())),
            Limits::new(300.0),
            Box::new(|_| {}),
        );
        assert!(camera.wait_finished(LONG));
        assert_eq!(
            camera.state(),
            CameraState::Failed(CameraError::Unsupported)
        );
    }
    assert!(wait_idle(LONG));
}

#[test]
fn error_texts_hold_no_detail() {
    let detail = "/Users/somebody/clip.mov";
    for error in [
        CameraError::Start(detail.into()),
        CameraError::Save(detail.into()),
    ] {
        assert!(!error.to_string().contains('/'));
    }
}
