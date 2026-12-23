//! Voice recording in the message box: the fake microphone, a temp folder of recordings and
//! the virtual clock. Nothing here opens a device.

mod support;

use rune::{FakeMicrophone, Key, MicPermission, Mods, Runtime};
use rusty_slack::ui::{self, Devices, FakeDevices, MicCapture, State, theme::THREAD_MIN_W};
use slack_core::Command;
use slack_core::record::{RecordKind, UNSUPPORTED_HELP};
use std::cell::RefCell;
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;
use support::{
    count, demo_state, focused_key, has_key, has_text, info, launch, press, settle, step,
    type_text, wait,
};

const MIC: &str = "composer-mic";
const STOP: &str = "record-stop";
const BIN: &str = "record-discard";
const PLAY: &str = "record-play";
const DISMISS: &str = "record-dismiss";
const RETRY: &str = "record-retry";
const SETTINGS: &str = "record-settings";
const INPUT: &str = "composer-input";
const PREVIEW: &str = "record-card";
const DENIED: &str = "Rusty Slack can't use the microphone";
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
    click(&mut rt, DISMISS);
    assert!(!has_text(&rt, "Couldn't start the microphone"));
    assert!(!disabled(&rt, MIC));
    // Try again asks under a new id, and records once the start works.
    click(&mut rt, MIC);
    fs::remove_file(&dir).unwrap();
    click(&mut rt, RETRY);
    assert!(has_key(&rt, STOP));
    assert_eq!(files(&dir, "json").len(), 1);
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

/// A microphone the system refuses; counts the trips to System Settings.
struct Denied(Rc<RefCell<usize>>);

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
    let (mut rt, dir) = rig(Box::new(Denied(opened.clone())));
    click(&mut rt, MIC);
    assert!(has_text(&rt, DENIED));
    assert!(has_text(
        &rt,
        "Allow it in System Settings, then try again."
    ));
    assert!(has_key(&rt, DISMISS) && !has_key(&rt, RETRY));
    click(&mut rt, SETTINGS);
    assert_eq!(*opened.borrow(), 1);
    assert!(has_text(&rt, DENIED), "the card stays");
    click(&mut rt, DISMISS);
    assert!(!has_text(&rt, DENIED));
    assert!(!disabled(&rt, MIC));
    assert!(files(&dir, "json").is_empty());
}

fn sends(rt: &Runtime<State>) -> usize {
    count(rt, |c| matches!(c, Command::SendDoc { .. }))
}

/// Puts the caret in composer `key` and types `text`.
fn write(rt: &mut Runtime<State>, key: &str, text: &str) {
    click(rt, key);
    type_text(rt, text);
    settle(rt);
}

fn enter(rt: &mut Runtime<State>) {
    press(rt, Key::Enter, Mods::NONE);
    settle(rt);
}

/// Opens #general and its first thread.
fn open_thread(rt: &mut Runtime<State>) {
    rt.click("CDEMOGEN");
    wait(rt, "the channel", |s| {
        s.view_state().selected.as_deref() == Some("CDEMOGEN")
    });
    let messages = &rt.state.view_state().messages;
    let root = messages.iter().find(|m| m.reply_count > 0);
    let root = root.expect("a thread root").ts.clone();
    rt.click(&format!("replies-{root}"));
    wait(rt, "the thread", |s| s.view_state().thread.is_some());
}

#[test]
fn enter_does_not_send_while_recording() {
    let (mut rt, _) = fake(FakeMicrophone::default());
    open_thread(&mut rt);
    write(&mut rt, INPUT, "hello");
    click(&mut rt, MIC);
    write(&mut rt, INPUT, "!");
    enter(&mut rt);
    assert!(disabled(&rt, "composer-send"));
    click(&mut rt, "composer-send");
    assert_eq!(sends(&rt), 0);
    // The thread's composer looks at its own recording only.
    write(&mut rt, "thread-composer-input", "a reply");
    enter(&mut rt);
    assert_eq!(sends(&rt), 1);
    // And the channel's at its own.
    click(&mut rt, BIN);
    click(&mut rt, "thread-composer-mic");
    write(&mut rt, "thread-composer-input", "another");
    enter(&mut rt);
    assert_eq!(sends(&rt), 1, "the reply waits");
    write(&mut rt, INPUT, "");
    enter(&mut rt);
    assert_eq!(sends(&rt), 2, "the channel's goes");
}

#[test]
fn scheduling_is_off_while_a_recording_is_open() {
    let (mut rt, _) = fake(FakeMicrophone::default());
    write(&mut rt, INPUT, "later");
    assert!(rt.state.channel_schedulable());
    click(&mut rt, MIC);
    assert!(!rt.state.channel_schedulable(), "recording");
    click(&mut rt, STOP);
    assert!(!rt.state.channel_schedulable(), "in the preview");
    click(&mut rt, BIN);
    assert!(rt.state.channel_schedulable());
}

/// The thread beside the channel at its narrowest: the reply box drops the clip buttons.
fn narrow_thread(rt: &mut Runtime<State>) {
    open_thread(rt);
    let (x, y) = rt.find("inspector-grip").expect("thread grip");
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_move(x + 600.0, y);
    step(rt, 1.0 / 60.0);
    rt.pointer_up(x + 600.0, y);
    settle(rt);
    let width = info(rt, "thread-composer").unwrap().rect[2];
    assert!(width <= THREAD_MIN_W, "{width}");
}

#[test]
fn the_plus_menu_records_in_a_narrow_thread() {
    let (mut rt, _) = fake(FakeMicrophone::default());
    narrow_thread(&mut rt);
    assert!(!has_key(&rt, "thread-composer-mic"));
    assert!(!has_key(&rt, "thread-composer-video"));
    click(&mut rt, "thread-composer-plus");
    assert!(disabled(&rt, "record-video"));
    assert!(!disabled(&rt, "record-audio"));
    click(&mut rt, "record-audio");
    assert!(has_key(&rt, "thread-record-stop"));
    // One recording at a time: the item is off.
    click(&mut rt, "thread-composer-plus");
    assert!(disabled(&rt, "record-audio"));
}

fn esc(rt: &mut Runtime<State>) {
    press(rt, Key::Escape, Mods::NONE);
    settle(rt);
}

fn reads(rt: &Runtime<State>) -> usize {
    count(rt, |c| matches!(c, Command::MarkRead { .. }))
}

#[test]
fn esc_stops_and_never_discards() {
    let (mut rt, dir) = fake(FakeMicrophone::default());
    // From an empty composer, whose Esc marks the conversation read.
    click(&mut rt, INPUT);
    click(&mut rt, MIC);
    click(&mut rt, INPUT);
    let read = reads(&rt);
    // A list and a menu close first.
    write(&mut rt, INPUT, "@");
    esc(&mut rt);
    assert!(has_key(&rt, STOP), "the list closed");
    click(&mut rt, "composer-plus");
    esc(&mut rt);
    assert!(!has_key(&rt, "upload-menu") && has_key(&rt, STOP));
    press(&mut rt, Key::Backspace, Mods::NONE);
    click(&mut rt, INPUT);
    esc(&mut rt);
    assert!(!has_key(&rt, STOP) && has_key(&rt, PLAY));
    assert_eq!(reads(&rt), read, "the same press marks nothing read");
    esc(&mut rt);
    assert!(has_key(&rt, PLAY));
    assert_eq!(files(&dir, "wav").len(), 1);
    // With nothing focused.
    click(&mut rt, BIN);
    click(&mut rt, MIC);
    rt.update(|_, tx| tx.blur());
    settle(&mut rt);
    assert_eq!(focused_key(&rt), None);
    let read = reads(&rt);
    esc(&mut rt);
    assert!(has_key(&rt, PLAY));
    assert_eq!(reads(&rt), read);
}

#[test]
fn esc_leaves_a_prompt_waiting() {
    let answer = Rc::new(RefCell::new(None::<Answer>));
    let (mut rt, dir) = rig(Box::new(Prompt {
        answer,
        mics: Rc::default(),
    }));
    click(&mut rt, MIC);
    esc(&mut rt);
    assert!(has_text(&rt, "Waiting for permission"));
    assert!(files(&dir, "json").is_empty());
}

/// The names of the focusable controls under keys starting with `record-`.
fn record_controls(rt: &Runtime<State>) -> Vec<(String, String)> {
    let all = rt.elements().into_iter().filter(|e| !e.exiting);
    all.filter(|e| e.focusable)
        .filter_map(|e| {
            let key = e.key.filter(|k| k.starts_with("record-"))?;
            Some((key, e.accessible_name.unwrap_or_default()))
        })
        .collect()
}

fn named(rt: &Runtime<State>, expected: &[(&str, &str)]) {
    let mut got = record_controls(rt);
    got.sort();
    let mut expected: Vec<(String, String)> = expected
        .iter()
        .map(|(k, n)| (k.to_string(), n.to_string()))
        .collect();
    expected.sort();
    assert_eq!(got, expected);
}

/// Tabs until `key` has the focus.
fn tab_to(rt: &mut Runtime<State>, key: &str) {
    for _ in 0..200 {
        if focused_key(rt).as_deref() == Some(key) {
            return;
        }
        press(rt, Key::Tab, Mods::NONE);
    }
    panic!("Tab never reached {key}");
}

#[test]
fn every_record_control_has_a_name() {
    let (mut rt, _) = fake(FakeMicrophone::default());
    click(&mut rt, MIC);
    named(&rt, &[(BIN, "Discard recording"), (STOP, "Stop recording")]);
    // Tab reaches them, and Space and Enter press them.
    tab_to(&mut rt, STOP);
    press(&mut rt, Key::Text(" ".into()), Mods::NONE);
    settle(&mut rt);
    named(
        &rt,
        &[(PREVIEW, "Voice clip, 0:01"), (BIN, "Remove voice clip")],
    );
    tab_to(&mut rt, BIN);
    enter(&mut rt);
    assert_eq!(record_controls(&rt), [], "discarded");

    let opened = Rc::new(RefCell::new(0));
    let (mut rt, _) = rig(Box::new(Denied(opened.clone())));
    click(&mut rt, MIC);
    named(
        &rt,
        &[(SETTINGS, "Open System Settings"), (DISMISS, "Dismiss")],
    );
    tab_to(&mut rt, SETTINGS);
    enter(&mut rt);
    assert_eq!(*opened.borrow(), 1);
    tab_to(&mut rt, DISMISS);
    enter(&mut rt);
    assert!(record_controls(&rt).is_empty());

    let (mut rt, dir) = fake(FakeMicrophone::default());
    fs::write(&dir, b"x").unwrap();
    click(&mut rt, MIC);
    named(&rt, &[(RETRY, "Try again"), (DISMISS, "Dismiss")]);
    fs::remove_file(&dir).unwrap();
    tab_to(&mut rt, RETRY);
    enter(&mut rt);
    assert_eq!(focused_key(&rt).as_deref(), Some(STOP));
}

/// Everything announced while `seconds` pass, frame by frame.
fn heard(rt: &mut Runtime<State>, seconds: f64) -> Vec<String> {
    let mut all = said(rt);
    for _ in 0..(seconds / 0.05).round() as usize {
        step(rt, 0.05);
        all.extend(said(rt));
    }
    all
}

#[test]
fn state_changes_are_announced_once() {
    let (mut rt, _) = fake(FakeMicrophone::default());
    said(&mut rt);
    rt.click(MIC);
    assert_eq!(heard(&mut rt, 1.0), ["Recording started"]);
    rt.click(STOP);
    assert_eq!(heard(&mut rt, 1.0), ["Recording stopped"]);
    rt.click(BIN);
    assert!(heard(&mut rt, 1.0).is_empty());

    let (mut rt, _) = rig(Box::new(Denied(Rc::default())));
    said(&mut rt);
    rt.click(MIC);
    assert_eq!(heard(&mut rt, 1.0), [DENIED]);
}

#[test]
fn focus_moves_from_record_to_stop() {
    let (mut rt, _) = fake(FakeMicrophone::default());
    tab_to(&mut rt, MIC);
    enter(&mut rt);
    assert_eq!(focused_key(&rt).as_deref(), Some(STOP));
    enter(&mut rt);
    // Not the bin: a second Enter must not discard.
    assert_eq!(focused_key(&rt).as_deref(), Some(PREVIEW));
    enter(&mut rt);
    assert!(has_key(&rt, PLAY));
    tab_to(&mut rt, BIN);
    enter(&mut rt);
    assert_eq!(focused_key(&rt).as_deref(), Some(INPUT));
    // A recording that stops by itself keeps the focus on its card.
    let (mut rt, _) = fake(FakeMicrophone::default().unplug_after(2.0));
    tab_to(&mut rt, MIC);
    enter(&mut rt);
    run(&mut rt, 3.0, 0.05);
    assert_eq!(focused_key(&rt).as_deref(), Some(PREVIEW));
    // Typing is left alone.
    let (mut rt, _) = fake(FakeMicrophone::default());
    click(&mut rt, MIC);
    click(&mut rt, INPUT);
    esc(&mut rt);
    assert_eq!(focused_key(&rt).as_deref(), Some(INPUT));
}

#[test]
fn video_controls_stay_disabled() {
    let (mut rt, _) = fake(FakeMicrophone::default());
    assert!(disabled(&rt, "composer-video"));
    click(&mut rt, "composer-plus");
    assert!(disabled(&rt, "record-video"));
}

#[test]
fn without_recording_support_the_controls_are_disabled() {
    let mut state = demo_state();
    let dir = std::env::temp_dir().join("rusty-slack-record-unsupported");
    state.set_recording(Box::new(FakeDevices::default()), dir);
    state.set_recording_supported(false);
    let mut rt = launch(state, true);
    wait(&mut rt, "the channel", |s| {
        !s.view_state().messages.is_empty()
    });
    assert!(disabled(&rt, MIC) && disabled(&rt, "composer-video"));
    let help = info(&rt, MIC).unwrap().help;
    assert_eq!(help.as_deref(), Some(UNSUPPORTED_HELP));
    click(&mut rt, "composer-plus");
    assert!(disabled(&rt, "record-audio") && disabled(&rt, "record-video"));
}

#[test]
fn the_plus_menu_has_gifs_and_recording() {
    let (mut rt, _) = fake(FakeMicrophone::default());
    wait(&mut rt, "the GIF pref", |s| s.view_state().gifs_allowed);
    click(&mut rt, "composer-plus");
    assert!(has_key(&rt, "attach-gif") && has_key(&rt, "upload-computer"));
    assert!(disabled(&rt, "record-video"));
    click(&mut rt, "record-audio");
    assert!(has_key(&rt, STOP));
}
