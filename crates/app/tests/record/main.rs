//! Voice recording in the message box: the fake microphone, a temp folder of recordings and
//! the virtual clock. Nothing here opens a device.

#[path = "../clip_rig/mod.rs"]
mod clip_rig;
mod devices;
mod focus;
mod kept;
mod marker;
mod play;
mod send;
mod stops;
#[path = "../support/mod.rs"]
mod support;
mod video;
mod video_preview;
mod windows;

use devices::Denied;
use rune::{FakeMicrophone, Key, KeyEvent, Mods, PhysicalInput, PhysicalKeyCode, Runtime};
use rusty_slack::ui::{self, Devices, FakeDevices, State, theme::THREAD_MIN_W};
use slack_core::record::{CardButton, Fault, RecordKind, UNSUPPORTED_HELP, VIDEO_HELP, card};
use slack_core::{Command, Status};
use std::cell::RefCell;
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};
use support::{
    count, demo_state, focused_key, has_key, has_text, info, launch, press, settle, step,
    type_text, wait,
};

const MIC: &str = "composer-mic";
const VIDEO: &str = "composer-video";
const STOP: &str = "record-stop";
const BIN: &str = "record-discard";
const PLAY: &str = "record-play";
const SEEK: &str = "record-seek";
const DISMISS: &str = "record-dismiss";
const RETRY: &str = "record-retry";
const SETTINGS: &str = "record-settings";

/// What this system's card says of a refused microphone, and its settings button, if it has one.
fn refusal() -> (&'static str, Option<&'static str>) {
    let os = std::env::consts::OS;
    let card = card(os, Fault::Denied(RecordKind::Voice));
    let button = card.buttons.contains(&CardButton::OpenSettings);
    let label = button.then(|| CardButton::OpenSettings.label(os));
    (card.detail.unwrap(), label)
}
const INPUT: &str = "composer-input";
const PREVIEW: &str = "record-card";
const DENIED: &str = "Rusty Slack can't use the microphone";
const SAVE_FAILED: &str = "Couldn't save the recording properly. It is kept.";
const LOST: &str = "Couldn't save the recording.";

/// The demo's open channel with recording on `devices`, and its folder of recordings.
fn rig(devices: Box<dyn Devices>) -> (tempfile::TempDir, Runtime<State>, PathBuf) {
    let (tmp, dir) = scratch();
    let rt = rig_on(demo_state(), devices, &dir);
    (tmp, rt, dir)
}

/// Recording on `devices` into `dir`, on a system without it too: the demo has none there.
fn set_recording(state: &mut State, devices: Box<dyn Devices>, dir: &Path) {
    state.set_recording(devices, dir.to_path_buf());
    state.set_recording_supported(true);
}

/// `state` with recording on `devices` into `dir`, its earlier recordings read.
fn rig_on(mut state: State, devices: Box<dyn Devices>, dir: &Path) -> Runtime<State> {
    set_recording(&mut state, devices, dir);
    let mut rt = launch(state, true);
    rt.poll = Some(ui::poll);
    ready(&mut rt);
    rt
}

fn ready(rt: &mut Runtime<State>) {
    wait(rt, "the channel and the recordings", |s| {
        let v = s.view_state();
        !v.messages.is_empty() && v.status == Status::Ready && s.recordings_restored()
    });
}

/// Draws frames until core's toast shows, and checks that it is drawn. Core clears it after
/// seconds of real time, so each frame looks for it: a second of frames on a busy machine could
/// miss it, and after [`settle`] on a slow core it can be gone.
fn see_toast(rt: &mut Runtime<State>) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while rt.state.view_state().toast.is_none() {
        assert!(Instant::now() < deadline, "no toast");
        rt.invalidate();
        step(rt, 0.0);
        std::thread::sleep(Duration::from_millis(1));
        rt.state.refresh();
    }
    rt.invalidate();
    step(rt, 0.0);
    let text = rt.state.view_state().toast.as_ref().unwrap().text.clone();
    assert!(has_text(rt, &text), "the toast is drawn");
    settle(rt);
}

/// A folder that is not there yet, inside a temp folder the guard removes: keep it bound.
fn scratch() -> (tempfile::TempDir, PathBuf) {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("recordings");
    (tmp, dir)
}

fn fake(mic: FakeMicrophone) -> (tempfile::TempDir, Runtime<State>, PathBuf) {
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
    let (_tmp, mut rt, dir) = fake(FakeMicrophone::default());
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
    assert!(!disabled(&rt, PLAY));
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
    let (_tmp, mut rt, dir) = fake(FakeMicrophone::default());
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
    let (_tmp, mut rt, dir) = fake(FakeMicrophone::default());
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
    let (_tmp, mut rt, dir) = fake(FakeMicrophone::default());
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
    let (_tmp, mut rt, dir) = fake(FakeMicrophone::default());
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
fn the_cap_stops_on_the_virtual_clock() {
    // A low rate keeps the file of five minutes small.
    let (_tmp, mut rt, dir) = fake(FakeMicrophone::samples(8000, vec![0.3; 8000]));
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
    let (_tmp, mut rt, dir) = fake(FakeMicrophone::default().unplug_after(2.0));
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
    let (_tmp, mut rt, _) = fake(FakeMicrophone::default());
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
        let v = s.view_state();
        v.selected.as_deref() == Some("CDEMOGEN") && v.messages.iter().any(|m| m.reply_count > 0)
    });
    let messages = &rt.state.view_state().messages;
    let root = messages.iter().find(|m| m.reply_count > 0);
    let root = root.expect("a thread root").ts.clone();
    rt.click(&format!("replies-{root}"));
    wait(rt, "the thread", |s| s.view_state().thread.is_some());
}

#[test]
fn enter_does_not_send_while_recording() {
    let (_tmp, mut rt, _) = fake(FakeMicrophone::default());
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
    let (_tmp, mut rt, _) = fake(FakeMicrophone::default());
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
    let (_tmp, mut rt, _) = fake(FakeMicrophone::default());
    narrow_thread(&mut rt);
    assert!(!has_key(&rt, "thread-composer-mic"));
    assert!(!has_key(&rt, "thread-composer-video"));
    click(&mut rt, "thread-composer-plus");
    assert!(!disabled(&rt, "record-video"));
    assert!(!disabled(&rt, "record-audio"));
    click(&mut rt, "record-audio");
    assert!(has_key(&rt, "thread-record-stop"));
    // One recording at a time: the item is off.
    click(&mut rt, "thread-composer-plus");
    assert!(disabled(&rt, "record-audio") && disabled(&rt, "record-video"));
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
    let (_tmp, mut rt, dir) = fake(FakeMicrophone::default());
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

/// A key held down: an auto-repeat of its press.
fn repeat(rt: &mut Runtime<State>, key: Key, code: PhysicalKeyCode) {
    let mods = Mods::NONE;
    let input = PhysicalInput::Key {
        key: code,
        mods,
        pressed: true,
        repeat: true,
        text: None,
        consumed_mods: Default::default(),
    };
    rt.physical_key_input(input, KeyEvent { key, mods }, None);
    settle(rt);
}

#[test]
fn a_held_esc_does_nothing_more_after_it_stopped() {
    let (_tmp, mut rt, _) = fake(FakeMicrophone::default());
    // An empty composer's Esc marks the conversation read.
    click(&mut rt, INPUT);
    click(&mut rt, MIC);
    click(&mut rt, INPUT);
    let read = reads(&rt);
    esc(&mut rt);
    assert!(!has_key(&rt, STOP));
    for _ in 0..3 {
        repeat(&mut rt, Key::Escape, PhysicalKeyCode::Escape);
    }
    assert_eq!(reads(&rt), read, "repeats mark nothing read");
    // The next press is a press again.
    click(&mut rt, INPUT);
    esc(&mut rt);
    assert!(reads(&rt) > read);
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
    let (_tmp, mut rt, _) = fake(FakeMicrophone::default());
    click(&mut rt, MIC);
    named(&rt, &[(BIN, "Discard recording"), (STOP, "Stop recording")]);
    // Tab reaches them, and Space and Enter press them.
    tab_to(&mut rt, STOP);
    press(&mut rt, Key::Text(" ".into()), Mods::NONE);
    settle(&mut rt);
    named(
        &rt,
        &[
            (PLAY, "Play voice clip"),
            (SEEK, "Position, 0:00 of 0:01, voice clip"),
            (BIN, "Remove voice clip"),
        ],
    );
    tab_to(&mut rt, BIN);
    enter(&mut rt);
    assert_eq!(record_controls(&rt), [], "discarded");

    let opened = Rc::new(RefCell::new(0));
    let (_tmp, mut rt, _) = rig(Box::new(Denied(opened.clone())));
    click(&mut rt, MIC);
    if let Some(label) = refusal().1 {
        named(&rt, &[(SETTINGS, label), (DISMISS, "Dismiss")]);
        tab_to(&mut rt, SETTINGS);
        enter(&mut rt);
        assert_eq!(*opened.borrow(), 1);
    } else {
        named(&rt, &[(DISMISS, "Dismiss")]);
    }
    tab_to(&mut rt, DISMISS);
    enter(&mut rt);
    assert!(record_controls(&rt).is_empty());

    let (_tmp, mut rt, dir) = fake(FakeMicrophone::default());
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
    let (_tmp, mut rt, _) = fake(FakeMicrophone::default());
    said(&mut rt);
    rt.click(MIC);
    assert_eq!(heard(&mut rt, 1.0), ["Recording started"]);
    rt.click(STOP);
    assert_eq!(heard(&mut rt, 1.0), ["Recording stopped"]);
    rt.click(BIN);
    assert!(heard(&mut rt, 1.0).is_empty());

    let (_tmp, mut rt, _) = rig(Box::new(Denied(Rc::default())));
    said(&mut rt);
    rt.click(MIC);
    assert_eq!(heard(&mut rt, 1.0), [DENIED]);
}

#[test]
fn focus_moves_from_record_to_stop() {
    let (_tmp, mut rt, _) = fake(FakeMicrophone::default());
    tab_to(&mut rt, MIC);
    enter(&mut rt);
    assert_eq!(focused_key(&rt).as_deref(), Some(STOP));
    enter(&mut rt);
    // Not the bin: a second Enter must not discard.
    assert_eq!(focused_key(&rt).as_deref(), Some(PLAY));
    tab_to(&mut rt, BIN);
    enter(&mut rt);
    assert_eq!(focused_key(&rt).as_deref(), Some(INPUT));
    tab_to(&mut rt, VIDEO);
    enter(&mut rt);
    assert_eq!(focused_key(&rt).as_deref(), Some(STOP));
    // A recording that stops by itself keeps the focus on its card.
    let (_tmp, mut rt, _) = fake(FakeMicrophone::default().unplug_after(2.0));
    tab_to(&mut rt, MIC);
    enter(&mut rt);
    run(&mut rt, 3.0, 0.05);
    assert_eq!(focused_key(&rt).as_deref(), Some(PLAY));
    // Typing is left alone.
    let (_tmp, mut rt, _) = fake(FakeMicrophone::default());
    click(&mut rt, MIC);
    click(&mut rt, INPUT);
    esc(&mut rt);
    assert_eq!(focused_key(&rt).as_deref(), Some(INPUT));
}

/// A real account until [`slack_core::record::VIDEO_CLIPS_AVAILABLE`] is on.
#[test]
fn the_video_controls_are_off_on_a_real_account_and_say_why() {
    let (_tmp, mut rt, _) = fake(FakeMicrophone::default());
    rt.state.set_video_available(false);
    rt.invalidate();
    settle(&mut rt);
    click(&mut rt, "composer-plus");
    for key in [VIDEO, "record-video"] {
        let control = info(&rt, key).unwrap();
        assert!(control.disabled, "{key}");
        assert_eq!(control.help.as_deref(), Some(VIDEO_HELP), "{key}");
    }
    assert!(!disabled(&rt, MIC) && !disabled(&rt, "record-audio"));
}

#[test]
fn without_recording_support_the_controls_are_disabled() {
    let mut state = demo_state();
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().to_path_buf();
    state.set_recording(Box::new(FakeDevices::default()), dir);
    state.set_recording_supported(false);
    let mut rt = launch(state, true);
    wait(&mut rt, "the channel", |s| {
        !s.view_state().messages.is_empty()
    });
    assert!(disabled(&rt, MIC) && disabled(&rt, VIDEO));
    for key in [MIC, VIDEO] {
        let help = info(&rt, key).unwrap().help;
        assert_eq!(help.as_deref(), Some(UNSUPPORTED_HELP), "{key}");
    }
    click(&mut rt, "composer-plus");
    assert!(disabled(&rt, "record-audio") && disabled(&rt, "record-video"));
}

/// The demo as it starts: voice on every system, video on the Mac. Each system is asked for, so
/// that every gate sees all three.
#[test]
fn the_demo_records_voice_everywhere_and_video_on_the_mac() {
    for os in [None, Some("macos"), Some("linux"), Some("windows")] {
        let tmp = tempfile::tempdir().unwrap();
        let mut state = State::demo(None, false, chrono_tz::Tz::UTC, None);
        state.record_commands();
        if let Some(os) = os {
            state.set_recording_of(os);
        }
        state.set_recording(Box::new(FakeDevices::default()), tmp.path().to_path_buf());
        let mut rt = launch(state, true);
        ready(&mut rt);
        assert!(!disabled(&rt, MIC), "{os:?}");
        let video = os.unwrap_or(std::env::consts::OS) != "macos";
        assert_eq!(disabled(&rt, VIDEO), video, "{os:?}");
        if video {
            let help = info(&rt, VIDEO).unwrap().help;
            assert_eq!(help.as_deref(), Some(UNSUPPORTED_HELP), "{os:?}");
        }
    }
}

#[test]
fn the_plus_menu_has_gifs_and_recording() {
    let (_tmp, mut rt, _) = fake(FakeMicrophone::default());
    wait(&mut rt, "the GIF pref", |s| s.view_state().gifs_allowed);
    click(&mut rt, "composer-plus");
    assert!(has_key(&rt, "attach-gif") && has_key(&rt, "upload-computer"));
    assert!(!disabled(&rt, "record-video"));
    click(&mut rt, "record-audio");
    assert!(has_key(&rt, STOP));
}
