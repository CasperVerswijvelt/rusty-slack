//! The demo renders in both appearances: Rune's CPU painter, no window, no GPU.

use rune::{Env, Runtime};
use rusty_slack::ui::{self, State, theme::Theme};
use slack_core::{DemoWorkspace, Source};

/// A pixel of the pane's own fill (top right corner of the channel header), as `[r, g, b]`.
fn pane_pixel(system_dark: bool) -> [u8; 3] {
    let state = State::new(
        None,
        Some(Source::Demo {
            live: false,
            workspace: DemoWorkspace::Main,
        }),
        chrono_tz::Tz::UTC,
    );
    let mut rt = Runtime::new(state, ui::view, (1200.0, 800.0), Env::new(system_dark, 1.0));
    rt.frame(0.0);
    let (w, _h, rgba) = rt
        .capture_subtree_pixels("pane")
        .expect("capture the pane")
        .to_rgba()
        .expect("pixels");
    let at = (4 * w + (w - 8)) as usize * 4;
    [rgba[at], rgba[at + 1], rgba[at + 2]]
}

fn rgb8(c: rune::Color) -> [u8; 3] {
    // `Color` holds linear light; the capture is sRGB.
    let enc = |v: f32| {
        if v <= 0.003_130_8 {
            12.92 * v
        } else {
            1.055 * v.powf(1.0 / 2.4) - 0.055
        }
    };
    [c.r, c.g, c.b].map(|v| (enc(v) * 255.0).round() as u8)
}

#[test]
fn demo_snaps_light_and_dark() {
    let light = pane_pixel(false);
    let dark = pane_pixel(true);
    assert_eq!(
        light,
        rgb8(Theme::new(false).pane_bg),
        "light pane background"
    );
    assert_eq!(dark, rgb8(Theme::new(true).pane_bg), "dark pane background");
    assert_ne!(light, dark);
}
