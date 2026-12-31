//! Windows lets a snap or a program put a window below its minimum: it grows back once.

use super::support::{demo_state, settle};
use rune::{Env, Runtime, WindowPlacement};
use rusty_slack::ui::{self, State, theme::MIN_WINDOW};

fn drawn(os: &'static str) -> Runtime<State> {
    let mut state = demo_state();
    state.draw_as(os);
    let mut rt = Runtime::new(state, ui::view, MIN_WINDOW, Env::new(true, 1.0));
    rt.frame(0.0);
    settle(&mut rt);
    rt
}

/// The size asked of the window after it was placed at `size` points on a 1024x720 work area.
fn placed(rt: &mut Runtime<State>, size: (u32, u32), maximized: bool) -> Option<(f32, f32)> {
    let p = WindowPlacement {
        content_size: size,
        scale: 1.0,
        maximized,
        work_area: Some(((0, 0), (1024, 720))),
        ..Default::default()
    };
    rt.host.window_frame = None;
    rt.update(|s, tx| {
        ui::on_placement(s, p, tx);
    });
    rt.host.window_frame.take().and_then(|f| f.size)
}

#[test]
fn a_snapped_window_grows_back_once_on_windows() {
    let mut rt = drawn("windows");
    assert_eq!(placed(&mut rt, (900, 650), false), None);
    assert_eq!(placed(&mut rt, (498, 720), false), Some((732.0, 720.0)));
    assert_eq!(placed(&mut rt, (498, 360), false), None, "no loop");
    assert_eq!(placed(&mut rt, (732, 720), false), None);
    assert_eq!(placed(&mut rt, (498, 360), true), None, "maximised");
    assert_eq!(placed(&mut rt, (498, 360), false), Some(MIN_WINDOW));
}

#[test]
fn a_small_window_is_left_alone_elsewhere() {
    for os in ["linux", "macos"] {
        let mut rt = drawn(os);
        assert_eq!(placed(&mut rt, (498, 360), false), None, "{os}");
    }
}
