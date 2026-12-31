//! Off macOS the first placement fits the screen the window opened on, restored or not, and the
//! minimum size takes the system's text size before any placement (Wayland gives none).

use super::support::{demo_state, settle};
use rune::{Env, Runtime, WindowPlacement};
use rusty_slack::ui::{self, State, theme::MIN_WINDOW};

fn drawn(mut state: State, os: &'static str, text_scale: f32) -> Runtime<State> {
    state.draw_as(os);
    let mut rt = Runtime::new(state, ui::view, MIN_WINDOW, Env::new(true, 1.0));
    rt.set_system_text_scale(text_scale);
    rt.frame(0.0);
    settle(&mut rt);
    rt
}

/// The size asked of the window at its placement at 1200x800 on a 1366x720 work area.
fn placed(rt: &mut Runtime<State>) -> Option<(f32, f32)> {
    let p = WindowPlacement {
        content_size: (1200, 800),
        scale: 1.0,
        work_area: Some(((0, 0), (1366, 720))),
        ..Default::default()
    };
    rt.host.window_frame = None;
    rt.update(|s, tx| {
        ui::on_placement(s, p, tx);
    });
    rt.host.window_frame.take().and_then(|f| f.size)
}

#[test]
fn a_fresh_window_taller_than_its_screen_is_fitted_once() {
    let mut state = demo_state();
    state.fit_first_placement();
    let mut rt = drawn(state, "linux", 1.0);
    assert_eq!(placed(&mut rt), Some((1200.0, 720.0)));
    assert_eq!(placed(&mut rt), None);
}

#[test]
fn the_minimum_takes_the_text_size_without_a_placement() {
    let min_after_poll = |os| {
        let mut rt = drawn(demo_state(), os, 1.25);
        rt.host.window_size_limits = None;
        rt.update(|s, tx| {
            ui::poll(s, 0.0, tx);
        });
        rt.host.window_size_limits.take().map(|l| l.min)
    };
    assert_eq!(min_after_poll("linux"), Some((915.0, 675.0)));
    assert_eq!(min_after_poll("macos"), None);
}
