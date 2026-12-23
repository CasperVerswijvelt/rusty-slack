//! Preferences > Appearance: light, dark or follow the system. Headless, Rune's CPU painter.

mod support;
use rune::{Color, Env, Runtime};
use rusty_slack::ui::{self, State, theme::Theme};
use slack_auth::{SessionStore, StoredSession};
use slack_core::{Appearance, Settings};
use support::{demo_state, settle};

fn temp_dir(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("rs-appearance-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// The demo with Preferences open on Appearance, under a light or dark system.
fn prefs(state: State, system_dark: bool) -> Runtime<State> {
    let mut rt = Runtime::new(state, ui::view, (1200.0, 800.0), Env::new(system_dark, 1.0));
    rt.on_key = Some(ui::on_key);
    rt.frame(0.0);
    support::press(&mut rt, rune::Key::Command(','), rune::Mods::CMD);
    settle(&mut rt);
    rt
}

fn pick(rt: &mut Runtime<State>, choice: &str) {
    rt.click(&format!("prefs-appearance-{choice}"));
    settle(rt);
}

/// The painted pixels under `key`, as sRGB.
fn pixels(rt: &mut Runtime<State>, key: &str) -> (usize, Vec<u8>) {
    let (w, _, rgba) = rt
        .capture_subtree_pixels(key)
        .expect(key)
        .to_rgba()
        .expect("pixels");
    (w as usize, rgba)
}

/// The message pane's own fill, top right of its header.
fn pane(rt: &mut Runtime<State>) -> [u8; 3] {
    let (w, rgba) = pixels(rt, "pane");
    let at = (4 * w + w - 8) * 4;
    [rgba[at], rgba[at + 1], rgba[at + 2]]
}

fn rgb8(c: Color) -> [u8; 3] {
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

fn pane_bg(dark: bool) -> [u8; 3] {
    rgb8(Theme::new(dark).pane_bg)
}

#[test]
fn a_pick_repaints_at_once_and_is_saved() {
    let dir = temp_dir("pick");
    let mut state = demo_state();
    state.set_settings_dir(dir.clone());
    let mut rt = prefs(state, false);
    assert_eq!(pane(&mut rt), pane_bg(false));

    pick(&mut rt, "dark");
    assert_eq!(pane(&mut rt), pane_bg(true));
    assert_eq!(Settings::load(&dir).appearance, Appearance::Dark);
    rt.set_system_dark(true);
    pick(&mut rt, "light");
    assert_eq!(pane(&mut rt), pane_bg(false), "light under a dark system");
    assert_eq!(Settings::load(&dir).appearance, Appearance::Light);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn back_to_system_follows_the_system_again() {
    let mut rt = prefs(demo_state(), false);
    pick(&mut rt, "dark");
    pick(&mut rt, "system");
    assert_eq!(pane(&mut rt), pane_bg(false));
    for dark in [true, false] {
        rt.set_system_dark(dark);
        settle(&mut rt);
        assert_eq!(pane(&mut rt), pane_bg(dark));
    }
}

#[test]
fn increase_contrast_holds_with_a_forced_choice() {
    let mut state = demo_state();
    state.force_increased_contrast();
    let mut rt = prefs(state, false);
    // The rule under the dialog's title is the divider colour, an opaque grey with contrast on.
    for (choice, grey) in [("dark", [0x8a, 0x8d, 0x92]), ("light", [0x6e, 0x6c, 0x71])] {
        pick(&mut rt, choice);
        let (_, rgba) = pixels(&mut rt, "prefs");
        assert!(rgba.chunks(4).any(|p| p[..3] == grey), "{choice}");
    }
}

/// No saved session: the sign-in screen, with no Keychain and no network.
#[derive(Clone)]
struct NoSessions;

impl SessionStore for NoSessions {
    fn save(&self, _: &StoredSession) -> slack_auth::Result<()> {
        Ok(())
    }
    fn team_ids(&self) -> slack_auth::Result<Vec<String>> {
        Ok(Vec::new())
    }
    fn load_all(&self) -> slack_auth::Result<Vec<StoredSession>> {
        Ok(Vec::new())
    }
    fn delete(&self, _: &str) -> slack_auth::Result<()> {
        Ok(())
    }
}

#[test]
fn the_saved_choice_is_on_the_first_frame() {
    for (appearance, system_dark) in [(Appearance::Dark, false), (Appearance::Light, true)] {
        let dir = temp_dir("launch");
        let saved = Settings {
            appearance,
            ..Settings::default()
        };
        saved.save(&dir).unwrap();
        let state = State::launch(None, dir.clone(), NoSessions, chrono_tz::Tz::UTC);
        let env = Env::new(system_dark, 1.0);
        let mut rt = Runtime::new(state, ui::view, (800.0, 600.0), env);
        rt.frame(0.0);
        let (_, rgba) = pixels(&mut rt, "sign-in-screen");
        assert_eq!(rgba[..3], pane_bg(!system_dark), "{appearance:?}");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

/// Drags over the newest message and counts the background pixels the highlight changed.
fn highlighted(rt: &mut Runtime<State>) -> usize {
    let (_, r) = support::message_rows(rt).pop().expect("a message");
    rt.pointer_move(2.0, 2.0);
    settle(rt);
    let (_, before) = pixels(rt, "pane");
    let y = r[1] + r[3] - 14.0;
    rt.pointer_down(r[0] + 80.0, y);
    rt.pointer_move(r[0] + r[2] - 10.0, y);
    rt.pointer_up(r[0] + r[2] - 10.0, y);
    rt.pointer_move(2.0, 2.0);
    settle(rt);
    assert!(rt.selected_text().is_some_and(|s| !s.is_empty()));
    let (_, after) = pixels(rt, "pane");
    let bg = pane(rt);
    before
        .chunks(4)
        .zip(after.chunks(4))
        .filter(|(b, a)| {
            b[..3] == bg && b[..3].iter().zip(&a[..3]).any(|(b, a)| b.abs_diff(*a) > 25)
        })
        .count()
}

#[test]
fn selected_message_text_shows_under_a_forced_choice() {
    for (appearance, system_dark) in [("dark", false), ("light", true)] {
        let mut rt = prefs(demo_state(), system_dark);
        pick(&mut rt, appearance);
        support::press(&mut rt, rune::Key::Escape, rune::Mods::default());
        settle(&mut rt);
        let n = highlighted(&mut rt);
        assert!(n > 200, "{appearance:?}: {n}");
    }
}
