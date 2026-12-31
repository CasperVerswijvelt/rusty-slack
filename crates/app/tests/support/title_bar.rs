//! A window with the buttons Rune draws over its title bar off macOS.

use super::{demo_state, info, scratch, settle};
use rune::{ChromeInsets, Env, Runtime};
use rusty_slack::ui::{self, State, theme::MIN_WINDOW};

/// The three caption buttons of Windows, in window points.
pub const BUTTONS: f32 = 138.0;

/// Gives the window `leading` and `trailing` window buttons.
pub fn set_insets(rt: &mut Runtime<State>, leading: f32, trailing: f32) {
    rt.set_chrome_insets(ChromeInsets::new(leading, trailing, 32.0));
    rt.invalidate();
    settle(rt);
}

/// The smallest window at `zoom` percent, laid out as on `os`.
pub fn smallest(os: &'static str, zoom: u16) -> Runtime<State> {
    let k = f32::from(zoom) / 100.0;
    sized(os, zoom, (MIN_WINDOW.0 * k, MIN_WINDOW.1 * k))
}

pub fn sized(os: &'static str, zoom: u16, size: (f32, f32)) -> Runtime<State> {
    let (_tmp, dir) = scratch();
    std::fs::write(
        dir.join("settings.json"),
        format!(r#"{{"zoom_percent":{zoom}}}"#),
    )
    .unwrap();
    let mut state = demo_state();
    state.load_settings(&dir);
    state.draw_as(os);
    let mut rt = Runtime::new(state, ui::view, size, Env::new(true, 1.0));
    rt.on_key = Some(ui::on_key);
    rt.frame(0.0);
    rt.frame(1.0 / 60.0);
    settle(&mut rt);
    rt
}

pub fn rect(rt: &Runtime<State>, key: &str) -> [f32; 4] {
    info(rt, key)
        .unwrap_or_else(|| panic!("{key} not shown"))
        .rect
}

/// The window's width and what `leading` and `trailing` window points take of it, in the units
/// of the elements' rectangles.
pub fn ends(rt: &Runtime<State>, window_w: f32, leading: f32, trailing: f32) -> (f32, f32) {
    let k = window_w / rect(rt, "title-bar")[2];
    (leading / k, (window_w - trailing) / k)
}

/// No control lies under the window's buttons, which stay on top of everything.
pub fn assert_clear(rt: &Runtime<State>, window_w: f32, trailing: f32, what: &str) {
    let (_, end) = ends(rt, window_w, 0.0, trailing);
    let k = window_w / rect(rt, "title-bar")[2];
    let under: Vec<_> = rt
        .elements()
        .into_iter()
        .filter(|e| {
            let [x, y, w, h] = e.visible;
            e.focusable
                && !e.exiting
                && !e.inert
                && w > 0.0
                && h > 0.0
                && x + w > end + 0.5
                && y < 32.0 / k - 0.5
        })
        .map(|e| (e.key, e.visible))
        .collect();
    assert!(
        under.is_empty(),
        "{what}: under the window buttons: {under:?}"
    );
}
