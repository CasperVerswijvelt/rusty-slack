//! What the devices behind a recording answer: permission, a start that fails, a microphone
//! that goes away. None of them is real.

use super::*;
use rune::{App, AppSpec, Env, MicPermission, RecorderState, Recording, Waker};
use rusty_slack::ui::MicCapture;
use slack_core::record::RecordKind;
use std::cell::Cell;
use std::sync::{Arc, Mutex};

#[test]
fn without_devices_the_record_button_is_disabled() {
    // What a real account has until the device is wired.
    let mut rt = launch(demo_state(), true);
    wait(&mut rt, "the channel", |s| {
        !s.view_state().messages.is_empty()
    });
    assert!(disabled(&rt, MIC));
}

pub type Answer = Box<dyn FnOnce(MicPermission) + Send>;

/// A permission prompt that is answered when the test says.
pub struct Prompt {
    pub answer: Rc<RefCell<Option<Answer>>>,
    pub mics: Rc<RefCell<usize>>,
}

impl Devices for Prompt {
    fn permission(&self, _: RecordKind) -> MicPermission {
        MicPermission::Undetermined
    }
    fn request(&self, _: RecordKind, done: Answer) {
        *self.answer.borrow_mut() = Some(done);
    }
    fn open_settings(&self, _: RecordKind) {}
    fn mic(&self, path: &Path) -> Box<dyn MicCapture> {
        *self.mics.borrow_mut() += 1;
        FakeDevices::default().mic(path)
    }
}

#[test]
fn asking_shows_only_the_bin() {
    let answer = Rc::new(RefCell::new(None::<Answer>));
    let mics = Rc::new(RefCell::new(0));
    let (_tmp, mut rt, dir) = rig(Box::new(Prompt {
        answer: answer.clone(),
        mics: mics.clone(),
    }));
    click(&mut rt, MIC);
    assert!(has_text(&rt, "Waiting for permission"));
    assert!(has_key(&rt, BIN));
    assert!(!has_key(&rt, STOP) && !has_key(&rt, PLAY));
    assert!(disabled(&rt, MIC));
    click(&mut rt, BIN);
    assert!(!has_text(&rt, "Waiting for permission"));
    // A yes after the bin starts nothing.
    let late = answer.borrow_mut().take().unwrap();
    late(MicPermission::Granted);
    settle(&mut rt);
    assert_eq!(*mics.borrow(), 0);
    assert!(!has_key(&rt, STOP));
    assert!(files(&dir, "json").is_empty());
    // A yes while asking starts.
    click(&mut rt, MIC);
    let yes = answer.borrow_mut().take().unwrap();
    yes(MicPermission::Granted);
    settle(&mut rt);
    assert_eq!(*mics.borrow(), 1);
    assert!(has_key(&rt, STOP));
}

#[test]
fn a_late_yes_after_the_bin_never_starts_capture() {
    let answer = Rc::new(RefCell::new(None::<Answer>));
    let mics = Rc::new(RefCell::new(0));
    let (_tmp, mut rt, dir) = rig(Box::new(Prompt {
        answer: answer.clone(),
        mics: mics.clone(),
    }));
    click(&mut rt, MIC);
    let old = answer.borrow_mut().take().unwrap();
    click(&mut rt, BIN);
    // The next recording waits when the first one's yes comes, on the system's thread.
    click(&mut rt, MIC);
    std::thread::spawn(move || old(MicPermission::Granted))
        .join()
        .unwrap();
    settle(&mut rt);
    assert_eq!(*mics.borrow(), 0);
    assert!(has_text(&rt, "Waiting for permission") && !has_key(&rt, STOP));
    assert!(files(&dir, "json").is_empty());
    let own = answer.borrow_mut().take().unwrap();
    own(MicPermission::Granted);
    settle(&mut rt);
    assert_eq!(*mics.borrow(), 1);
    assert!(has_key(&rt, STOP));
}

/// A microphone whose recorder cannot open its input.
struct Broken;

impl Devices for Broken {
    fn permission(&self, _: RecordKind) -> MicPermission {
        MicPermission::Granted
    }
    fn request(&self, _: RecordKind, _: Answer) {
        unreachable!("it was answered before");
    }
    fn open_settings(&self, _: RecordKind) {}
    fn mic(&self, path: &Path) -> Box<dyn MicCapture> {
        FakeDevices::new(FakeMicrophone::wav("/nowhere/input.wav")).mic(path)
    }
}

#[test]
fn a_start_that_fails_says_couldnt_start_and_leaves_no_files() {
    let (_tmp, mut rt, dir) = rig(Box::new(Broken));
    click(&mut rt, MIC);
    assert!(has_text(&rt, "Couldn't start the microphone"));
    assert!(has_key(&rt, RETRY) && !has_key(&rt, STOP) && !has_key(&rt, PLAY));
    assert!(!ticking(&rt), "nothing captures");
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 0);
    click(&mut rt, RETRY);
    assert!(has_text(&rt, "Couldn't start the microphone"));
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 0);
}

/// A microphone the test moves by hand.
#[derive(Clone)]
pub struct ByHand {
    state: Arc<Mutex<RecorderState>>,
    waker: Arc<Mutex<Option<Waker>>>,
    /// Times it was told to stop while it ran.
    pub stops: Arc<AtomicUsize>,
}

impl ByHand {
    pub fn new() -> Self {
        ByHand {
            state: Arc::new(Mutex::new(RecorderState::Idle)),
            waker: Arc::default(),
            stops: Arc::default(),
        }
    }

    /// Changes state as the recorder's thread does.
    pub fn becomes(&self, state: RecorderState) {
        *self.state.lock().unwrap() = state;
        let wake = self.waker.lock().unwrap().clone().expect("a waker");
        std::thread::spawn(move || wake()).join().unwrap();
    }
}

impl MicCapture for ByHand {
    fn file_ext(&self) -> &str {
        "m4a"
    }
    fn start(&self) {
        *self.state.lock().unwrap() = RecorderState::Starting;
    }
    fn stop(&self) -> Result<Recording, String> {
        let mut state = self.state.lock().unwrap();
        if matches!(*state, RecorderState::Starting | RecorderState::Recording) {
            self.stops.fetch_add(1, Ordering::Relaxed);
        }
        *state = RecorderState::Stopped;
        Err("by hand".into())
    }
    fn cancel(&self) {
        *self.state.lock().unwrap() = RecorderState::Idle;
    }
    fn state(&self) -> RecorderState {
        self.state.lock().unwrap().clone()
    }
    fn elapsed(&self) -> f64 {
        2.0
    }
    fn level(&self) -> f32 {
        0.0
    }
    fn set_waker(&self, waker: Waker) {
        *self.waker.lock().unwrap() = Some(waker);
    }
}

impl Devices for ByHand {
    fn permission(&self, _: RecordKind) -> MicPermission {
        MicPermission::Granted
    }
    fn request(&self, _: RecordKind, _: Answer) {
        unreachable!("it was answered before");
    }
    fn open_settings(&self, _: RecordKind) {}
    fn mic(&self, _: &Path) -> Box<dyn MicCapture> {
        Box::new(self.clone())
    }
}

#[test]
fn an_interruption_is_heard_without_a_poll() {
    let (_tmp, at) = scratch();
    let mic = ByHand::new();
    let app = App::new(AppSpec::without_init("record", (1200.0, 800.0), ui::view));
    let (handle, devices) = (app.handle(), mic.clone());
    // No `poll`: only the waker brings news of the device, as while the window is away.
    let mut rt = app
        .init(move || {
            let mut state = State::demo(Some(handle), false, chrono_tz::Tz::UTC, None);
            set_recording(&mut state, Box::new(devices), &at);
            state
        })
        .headless_runtime((1200.0, 800.0), Env::new(true, 1.0));
    ready(&mut rt);
    click(&mut rt, MIC);
    mic.becomes(RecorderState::Recording);
    settle(&mut rt);
    assert!(has_key(&rt, STOP));
    mic.becomes(RecorderState::Interrupted("the input changed".into()));
    settle(&mut rt);
    assert!(!has_key(&rt, STOP) && has_key(&rt, PLAY));
}

#[test]
fn a_dropped_capture_stops_the_device() {
    let mic = ByHand::new();
    let (_tmp, mut rt, _) = rig(Box::new(mic.clone()));
    click(&mut rt, MIC);
    assert!(has_text(&rt, "Starting"), "no permission is waited for");
    mic.becomes(RecorderState::Recording);
    settle(&mut rt);
    assert!(has_key(&rt, STOP));
    drop(rt);
    assert_eq!(mic.stops.load(Ordering::Relaxed), 1);
}

/// A microphone the system refuses; counts the trips to System Settings.
pub struct Denied(pub Rc<RefCell<usize>>);

impl Devices for Denied {
    fn permission(&self, _: RecordKind) -> MicPermission {
        MicPermission::Denied
    }
    fn request(&self, _: RecordKind, _: Answer) {
        unreachable!("it was answered before");
    }
    fn open_settings(&self, _: RecordKind) {
        *self.0.borrow_mut() += 1;
    }
    fn mic(&self, _: &Path) -> Box<dyn MicCapture> {
        unreachable!("no microphone without permission");
    }
}

#[test]
fn a_denied_microphone_shows_the_card_and_opens_settings() {
    let opened = Rc::new(RefCell::new(0));
    let (_tmp, mut rt, dir) = rig(Box::new(Denied(opened.clone())));
    click(&mut rt, MIC);
    assert!(has_text(&rt, DENIED));
    let (detail, settings) = refusal();
    assert!(has_text(&rt, detail));
    assert!(has_key(&rt, DISMISS) && !has_key(&rt, RETRY));
    assert_eq!(has_key(&rt, SETTINGS), settings.is_some());
    if settings.is_some() {
        click(&mut rt, SETTINGS);
        assert_eq!(*opened.borrow(), 1);
    }
    assert!(has_text(&rt, DENIED), "the card stays");
    click(&mut rt, DISMISS);
    assert!(!has_text(&rt, DENIED));
    assert!(!disabled(&rt, MIC));
    assert!(files(&dir, "json").is_empty());
}

/// A microphone the person allows in System Settings after a no.
struct Allowed(Rc<Cell<MicPermission>>);

impl Devices for Allowed {
    fn permission(&self, _: RecordKind) -> MicPermission {
        self.0.get()
    }
    fn request(&self, _: RecordKind, _: Answer) {
        unreachable!("it was answered before");
    }
    fn open_settings(&self, _: RecordKind) {
        self.0.set(MicPermission::Granted);
    }
    fn mic(&self, path: &Path) -> Box<dyn MicCapture> {
        FakeDevices::default().mic(path)
    }
}

#[test]
fn a_microphone_allowed_in_settings_records_at_the_next_press() {
    let permission = Rc::new(Cell::new(MicPermission::Denied));
    let (_tmp, mut rt, dir) = rig(Box::new(Allowed(permission.clone())));
    click(&mut rt, MIC);
    match refusal().1 {
        Some(_) => click(&mut rt, SETTINGS),
        // Allowed by other means.
        None => permission.set(MicPermission::Granted),
    }
    assert!(has_text(&rt, DENIED) && files(&dir, "json").is_empty());
    click(&mut rt, MIC);
    assert!(!has_text(&rt, DENIED) && has_key(&rt, STOP));
}

#[test]
fn esc_leaves_a_prompt_waiting() {
    let answer = Rc::new(RefCell::new(None::<Answer>));
    let (_tmp, mut rt, dir) = rig(Box::new(Prompt {
        answer,
        mics: Rc::default(),
    }));
    click(&mut rt, MIC);
    esc(&mut rt);
    assert!(has_text(&rt, "Waiting for permission"));
    assert!(files(&dir, "json").is_empty());
}
