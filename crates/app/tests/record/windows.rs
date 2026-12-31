//! A recording in a conversation window beside the main one.

use super::*;
use support::windows::{self, in_window, is_open};

const RANDOM: &str = "CDEMORND";

#[test]
fn closing_its_window_keeps_it() {
    let (_tmp, dir) = scratch();
    let mut rt = windows::launch();
    set_recording(&mut rt.state, Box::new(FakeDevices::default()), &dir);
    ready(&mut rt);
    let key = windows::open(&mut rt, RANDOM);
    in_window(&mut rt, &key, |w| {
        click(w, MIC);
        run(w, 1.0, 0.05);
        assert!(has_key(w, STOP));
    });
    assert!(rt.request_close_window(&key));
    settle(&mut rt);
    assert!(!is_open(&rt, &key));
    let sidecar = fs::read_to_string(&files(&dir, "json")[0]).unwrap();
    assert!(sidecar.contains("\"finished\":true"));
    assert_eq!(files(&dir, "wav").len(), 1);

    rt.click(RANDOM);
    wait(&mut rt, "the channel", |s| {
        s.view_state().selected.as_deref() == Some(RANDOM)
    });
    assert!(has_key(&rt, PLAY), "it waits in the main window");
}

/// Off macOS an empty layer below the title bar, which popups keep to, lies over everything.
#[test]
fn a_window_with_buttons_on_its_title_bar_keeps_recording() {
    let (_tmp, dir) = scratch();
    let mut state = demo_state();
    state.draw_as("windows");
    let mut rt = rig_on(state, Box::new(FakeDevices::default()), &dir);
    support::title_bar::set_insets(&mut rt, 0.0, support::title_bar::BUTTONS);
    click(&mut rt, MIC);
    run(&mut rt, 1.0, 0.05);
    assert!(has_key(&rt, STOP));
}
