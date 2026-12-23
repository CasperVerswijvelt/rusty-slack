//! Voice recording in the message box: the fake microphone, a temp folder of recordings and
//! the virtual clock. Nothing here opens a device.

mod support;

use rune::{FakeMicrophone, MicPermission, Runtime};
use rusty_slack::ui::{self, Devices, FakeDevices, MicCapture, State};
use slack_core::record::RecordKind;
use std::cell::RefCell;
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;
use support::{demo_state, has_key, has_text, info, launch, settle, step, wait};

const MIC: &str = "composer-mic";
const STOP: &str = "record-stop";
const BIN: &str = "record-discard";
const PLAY: &str = "record-play";
const SAVE_FAILED: &str = "Couldn't save the recording properly. It is kept.";

/// The demo's open channel with recording on `devices`, and its folder of recordings.
fn rig(devices: Box<dyn Devices>) -> (Runtime<State>, PathBuf) {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    let name = format!("rusty-slack-record-test-{}-{n}", std::process::id());
    let dir = std::env::temp_dir().join(name);
    let _ = fs::remove_dir_all(&dir);
    let mut state = demo_state();
    state.set_recording(devices, dir.clone());
    let mut rt = launch(state, true);
    rt.poll = Some(ui::poll);
    wait(&mut rt, "the channel", |s| {
        !s.view_state().messages.is_empty()
    });
    (rt, dir)
}

fn fake(mic: FakeMicrophone) -> (Runtime<State>, PathBuf) {
    rig(Box::new(FakeDevices::new(mic)))
}

fn run(rt: &mut Runtime<State>, seconds: f64, dt: f64) {
    for _ in 0..(seconds / dt).round() as usize {
        step(rt, dt);
    }
}

fn click(rt: &mut Runtime<State>, key: &str) {
    rt.click(key);
    settle(rt);
}

/// The files of `dir` with extension `ext`.
fn files(dir: &Path, ext: &str) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    entries
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == ext))
        .collect()
}

fn disabled(rt: &Runtime<State>, key: &str) -> bool {
    info(rt, key)
        .unwrap_or_else(|| panic!("{key} not shown"))
        .disabled
}

fn said(rt: &mut Runtime<State>) -> Vec<String> {
    rt.take_announcements().into_iter().map(|a| a.0).collect()
}

#[test]
fn record_then_stop_shows_a_preview_with_its_length() {
    let (mut rt, dir) = fake(FakeMicrophone::default());
    said(&mut rt);
    click(&mut rt, MIC);
    // Headless, only the newest batch of announcements is kept.
    assert_eq!(said(&mut rt), ["Recording started"]);
    run(&mut rt, 11.5, 0.05);
    assert!(has_text(&rt, "0:12"), "the running time");
    assert!(has_key(&rt, STOP) && has_key(&rt, BIN));
    assert!(disabled(&rt, MIC), "one recording per composer");
    click(&mut rt, STOP);
    assert!(!has_key(&rt, STOP));
    assert!(has_text(&rt, "0:12"), "the preview's length");
    assert!(disabled(&rt, PLAY), "playing comes later");
    assert!(disabled(&rt, MIC));
    let wav = files(&dir, "wav");
    assert_eq!(wav.len(), 1);
    assert!(fs::metadata(&wav[0]).unwrap().len() > 44);
    let sidecar = fs::read_to_string(&files(&dir, "json")[0]).unwrap();
    assert!(sidecar.contains("\"finished\":true"), "{sidecar}");
    assert_eq!(said(&mut rt), ["Recording stopped"]);
}

#[test]
fn discard_deletes_the_file() {
    let (mut rt, dir) = fake(FakeMicrophone::default());
    // While recording.
    click(&mut rt, MIC);
    assert_eq!(files(&dir, "json").len(), 1);
    click(&mut rt, BIN);
    assert!(!has_key(&rt, BIN) && !has_key(&rt, STOP));
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 0);
    // In the preview.
    click(&mut rt, MIC);
    run(&mut rt, 1.0, 0.05);
    click(&mut rt, STOP);
    assert_eq!(files(&dir, "wav").len(), 1);
    click(&mut rt, BIN);
    assert!(!has_key(&rt, PLAY));
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 0);
    assert!(!disabled(&rt, MIC));
}

#[test]
fn record_again_after_discard() {
    let (mut rt, dir) = fake(FakeMicrophone::default());
    click(&mut rt, MIC);
    let first = files(&dir, "json");
    click(&mut rt, BIN);
    click(&mut rt, MIC);
    run(&mut rt, 2.5, 0.05);
    assert!(has_text(&rt, "0:03"));
    click(&mut rt, STOP);
    assert!(has_key(&rt, PLAY));
    assert_eq!(files(&dir, "wav").len(), 1);
    assert_ne!(files(&dir, "json"), first, "a new recording");
}

#[test]
fn a_start_that_cannot_write_says_so() {
    let (mut rt, dir) = fake(FakeMicrophone::default());
    // A file where the folder should be: the sidecar cannot be written.
    fs::write(&dir, b"x").unwrap();
    click(&mut rt, MIC);
    assert!(has_text(&rt, "Couldn't start the microphone"));
    assert!(!has_key(&rt, STOP) && !has_key(&rt, PLAY));
    assert!(!ticking(&rt), "nothing captures");
    click(&mut rt, BIN);
    assert!(!has_text(&rt, "Couldn't start the microphone"));
    assert!(!disabled(&rt, MIC));
    fs::remove_file(&dir).unwrap();
}

#[test]
fn a_save_that_fails_keeps_the_recording_and_says_so() {
    let (mut rt, dir) = fake(FakeMicrophone::default());
    click(&mut rt, MIC);
    // A folder where the sidecar's temp file goes: finishing cannot write it.
    let sidecar = files(&dir, "json").remove(0);
    fs::create_dir(sidecar.with_extension("json.tmp")).unwrap();
    run(&mut rt, 1.0, 0.05);
    click(&mut rt, STOP);
    assert!(has_key(&rt, PLAY));
    assert!(has_text(&rt, SAVE_FAILED));
    let wav = files(&dir, "wav");
    assert_eq!(wav.len(), 1);
    assert!(fs::metadata(&wav[0]).unwrap().len() > 44);
}

#[test]
fn without_devices_the_record_button_is_disabled() {
    // What a real account has until the device is wired.
    let mut rt = launch(demo_state(), true);
    wait(&mut rt, "the channel", |s| {
        !s.view_state().messages.is_empty()
    });
    assert!(disabled(&rt, MIC));
}

type Answer = Box<dyn FnOnce(MicPermission) + Send>;

/// A permission prompt that is answered when the test says.
struct Prompt {
    answer: Rc<RefCell<Option<Answer>>>,
    mics: Rc<RefCell<usize>>,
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
    let (mut rt, dir) = rig(Box::new(Prompt {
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
fn the_cap_stops_on_the_virtual_clock() {
    // A low rate keeps the file of five minutes small.
    let (mut rt, dir) = fake(FakeMicrophone::samples(8000, vec![0.3; 8000]));
    click(&mut rt, MIC);
    said(&mut rt);
    run(&mut rt, 298.0, 0.5);
    assert!(has_key(&rt, STOP));
    run(&mut rt, 2.0, 0.05);
    settle(&mut rt);
    assert!(!has_key(&rt, STOP) && has_key(&rt, PLAY));
    assert!(has_text(&rt, "5:00"));
    assert!(has_text(&rt, "Reached the 5 minute limit"));
    assert!(said(&mut rt).contains(&"Reached the 5 minute limit".to_string()));
    assert_eq!(files(&dir, "wav").len(), 1);
}

#[test]
fn an_unplugged_microphone_keeps_the_recording() {
    let (mut rt, dir) = fake(FakeMicrophone::default().unplug_after(2.0));
    click(&mut rt, MIC);
    run(&mut rt, 3.0, 0.05);
    assert!(!has_key(&rt, STOP) && has_key(&rt, PLAY));
    assert!(has_text(&rt, "0:02"));
    assert!(has_text(
        &rt,
        "The microphone changed, so recording stopped"
    ));
    let wav = files(&dir, "wav");
    assert!(fs::metadata(&wav[0]).unwrap().len() > 44);
}

/// Whether a wake at the recorder's pace is armed.
fn ticking(rt: &Runtime<State>) -> bool {
    rt.next_wake()
        .is_some_and(|d| d <= Duration::from_millis(100))
}

#[test]
fn no_wake_is_armed_when_not_recording() {
    let (mut rt, _) = fake(FakeMicrophone::default());
    assert!(!ticking(&rt), "idle");
    click(&mut rt, MIC);
    assert!(ticking(&rt), "recording");
    click(&mut rt, STOP);
    assert!(!ticking(&rt), "in the preview");
    click(&mut rt, BIN);
    click(&mut rt, MIC);
    click(&mut rt, BIN);
    assert!(!ticking(&rt), "discarded");
}
