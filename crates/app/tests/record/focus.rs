//! Linux never says that a window is covered: there a recording stops when its window loses
//! the focus, and is kept.

use super::devices::ByHand;
use super::*;
use support::windows::{self, in_window};

const LEFT: &str = "You left the window, so recording stopped";

/// A recording that runs, drawn as on `os`.
fn recording_on(os: &'static str) -> (tempfile::TempDir, Runtime<State>, PathBuf) {
    let (tmp, dir) = scratch();
    let mut state = demo_state();
    state.draw_as(os);
    let mut rt = rig_on(state, Box::new(FakeDevices::default()), &dir);
    click(&mut rt, MIC);
    run(&mut rt, 1.0, 0.05);
    assert!(has_key(&rt, STOP));
    (tmp, rt, dir)
}

fn goes_on(rt: &Runtime<State>, what: &str) {
    assert!(has_key(rt, STOP) && !has_text(rt, LEFT), "{what}");
}

fn kept(rt: &Runtime<State>, dir: &Path) {
    assert!(!has_key(rt, STOP) && has_key(rt, PLAY));
    assert!(has_text(rt, LEFT), "the card says why");
    assert_eq!(files(dir, "wav").len(), 1);
    let sidecar = fs::read_to_string(&files(dir, "json")[0]).unwrap();
    assert!(sidecar.contains("\"finished\":true"), "{sidecar}");
}

#[test]
fn on_linux_a_window_without_the_focus_stops_and_keeps() {
    let (_tmp, mut rt, dir) = recording_on("linux");
    said(&mut rt);
    rt.window_focus(false);
    run(&mut rt, 1.0, 0.05);
    kept(&rt, &dir);
}

#[test]
fn elsewhere_the_focus_says_nothing() {
    for os in ["macos", "windows"] {
        let (_tmp, mut rt, _) = recording_on(os);
        rt.window_focus(false);
        run(&mut rt, 2.0, 0.05);
        goes_on(&rt, os);
    }
}

#[test]
fn the_apps_own_doing_stops_nothing() {
    let (_tmp, mut rt, dir) = recording_on("linux");
    click(&mut rt, INPUT);
    run(&mut rt, 1.0, 0.05);
    goes_on(&rt, "the focus moved inside the window");
    // A focus that comes straight back.
    rt.window_focus(false);
    run(&mut rt, 0.1, 0.05);
    rt.window_focus(true);
    run(&mut rt, 1.0, 0.05);
    goes_on(&rt, "the focus came back");
    // Our tray menu, told before the focus goes and after.
    rt.update(|s, _| s.tray_menu_opened());
    rt.window_focus(false);
    run(&mut rt, 2.0, 0.05);
    goes_on(&rt, "the tray menu");
    rt.window_focus(true);
    run(&mut rt, 2.0, 0.05);
    rt.window_focus(false);
    run(&mut rt, 0.15, 0.05);
    rt.update(|s, _| s.tray_menu_opened());
    run(&mut rt, 2.0, 0.05);
    goes_on(&rt, "the tray menu, told late");
    // A menu left for another window does not keep it for ever.
    run(&mut rt, 10.0, 0.05);
    kept(&rt, &dir);
}

/// Rune reports the focus as it changes: a window that has not reported it yet keeps recording.
#[test]
fn a_window_that_never_said_it_has_the_focus_records() {
    let (_tmp, dir) = scratch();
    let mut state = demo_state();
    state.draw_as("linux");
    let mut rt = rig_on(state, Box::new(FakeDevices::default()), &dir);
    rt.window_focus(false);
    click(&mut rt, MIC);
    run(&mut rt, 2.0, 0.05);
    goes_on(&rt, "no report");
}

#[test]
fn on_linux_a_microphone_still_starting_is_dropped() {
    let (_tmp, dir) = scratch();
    let mut state = demo_state();
    state.draw_as("linux");
    let mut rt = rig_on(state, Box::new(ByHand::new()), &dir);
    click(&mut rt, MIC);
    assert!(has_key(&rt, BIN));
    rt.window_focus(false);
    run(&mut rt, 1.0, 0.05);
    assert!(!has_key(&rt, BIN) && !has_key(&rt, PLAY));
    assert_eq!(files(&dir, "json").len(), 0);
}

#[test]
fn the_window_that_shows_the_recorder_counts() {
    let (_tmp, dir) = scratch();
    let mut rt = windows::launch();
    rt.state.draw_as("linux");
    set_recording(&mut rt.state, Box::new(FakeDevices::default()), &dir);
    ready(&mut rt);
    let key = windows::open(&mut rt, "CDEMORND");
    in_window(&mut rt, &key, |w| {
        click(w, MIC);
        run(w, 1.0, 0.05);
    });
    rt.window_focus(false);
    in_window(&mut rt, &key, |w| {
        run(w, 1.0, 0.05);
        goes_on(w, "the main window's focus");
        w.window_focus(false);
        run(w, 1.0, 0.05);
        kept(w, &dir);
    });
}
