//! Preferences > Appearance: the custom theme, its picker and theme strings. Headless, demo.

use crate::support;
use rune::{Env, Key, Mods, Runtime};
use rusty_slack::ui::State;
use slack_core::{CustomTheme, Rgb, Settings, ThemeId};
use support::{demo_state, has_key, info, launch, press, settle, type_text};

fn temp_dir(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("rs-custom-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Preferences open on Appearance, saving into a fresh directory.
fn prefs(name: &str) -> (Runtime<State>, std::path::PathBuf) {
    let dir = temp_dir(name);
    let mut state = demo_state();
    state.set_settings_dir(dir.clone());
    let mut rt = launch(state, true);
    press(&mut rt, Key::Command(','), Mods::CMD);
    settle(&mut rt);
    (rt, dir)
}

fn click(rt: &mut Runtime<State>, key: &str) {
    rt.update(|_, tx| tx.scroll_into_view(key.to_string()));
    settle(rt);
    rt.click(key);
    settle(rt);
}

/// Replaces the text of the field `key`.
fn retype(rt: &mut Runtime<State>, key: &str, text: &str) {
    click(rt, key);
    press(rt, Key::Command('a'), Mods::CMD);
    type_text(rt, text);
    settle(rt);
}

fn field(rt: &Runtime<State>, key: &str) -> String {
    info(rt, key).expect(key).text.unwrap_or_default()
}

fn saved(dir: &std::path::Path) -> (ThemeId, Option<CustomTheme>) {
    let choice = Settings::load(dir).shared_theme;
    (choice.theme, choice.custom)
}

/// The frame's own fill, at the rail's bottom left.
fn frame(rt: &mut Runtime<State>) -> [u8; 3] {
    let (w, _, rgba) = rt
        .capture_subtree_pixels("rail")
        .expect("rail")
        .to_rgba()
        .expect("pixels");
    let at = rgba.len() - 2 * w as usize * 4 + 4;
    [rgba[at], rgba[at + 1], rgba[at + 2]]
}

#[test]
fn custom_color_edit_saves() {
    let (mut rt, dir) = prefs("edit");
    // A preset shows its colours.
    assert_eq!(field(&rt, "theme-hex-navigation"), "#611f69");
    assert_eq!(field(&rt, "theme-hex-badge"), "#e01e5a");
    assert!(!has_key(&rt, "theme-sidebar-filled"));
    assert!(!has_key(&rt, "theme-one-for-all"), "one workspace");

    // Half typed: the error, nothing saved, the text stays.
    retype(&mut rt, "theme-hex-badge", "#1234");
    assert!(has_key(&rt, "theme-hex-error-badge"));
    assert_eq!(saved(&dir), (ThemeId::Aubergine, None));
    assert_eq!(field(&rt, "theme-hex-badge"), "#1234");
    type_text(&mut rt, "56");
    settle(&mut rt);
    assert!(!has_key(&rt, "theme-hex-error-badge"));
    let custom = CustomTheme {
        badge: Some(Rgb(0x12, 0x34, 0x56)),
        ..CustomTheme::from_preset(ThemeId::Aubergine)
    };
    assert_eq!(saved(&dir), (ThemeId::Custom, Some(custom)));

    // The sidebar switch, and a preset tile as the reset: the fields follow.
    click(&mut rt, "theme-sidebar-filled");
    assert!(saved(&dir).1.expect("custom").sidebar_filled);
    click(&mut rt, "theme-jade");
    assert_eq!(saved(&dir).0, ThemeId::Jade);
    assert_eq!(field(&rt, "theme-hex-badge"), "#e01e5a");
    click(&mut rt, "theme-custom");
    assert_eq!(field(&rt, "theme-hex-badge"), "#123456");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn picker_drag_saves_only_at_the_end() {
    let (mut rt, dir) = prefs("drag");
    let before = frame(&mut rt);
    click(&mut rt, "theme-well-navigation");
    let [x, y, w, h] = info(&rt, "square").expect("square").rect;
    rt.pointer_move(x + w * 0.2, y + h * 0.5);
    rt.pointer_down(x + w * 0.2, y + h * 0.5);
    rt.pointer_move(x + w * 0.8, y + h * 0.6);
    settle(&mut rt);
    assert_eq!(Settings::load(&dir), Settings::default(), "nothing saved");
    assert_ne!(frame(&mut rt), before, "the window shows the drag");
    let shown = field(&rt, "theme-hex-navigation");
    assert_ne!(shown, "#611f69");
    rt.pointer_up(x + w * 0.8, y + h * 0.6);
    settle(&mut rt);
    let (theme, custom) = saved(&dir);
    assert_eq!(theme, ThemeId::Custom);
    assert_eq!(custom.expect("custom").navigation.to_hex(), shown);
    assert!(has_key(&rt, "theme-picker"), "still open");

    // A key step and a swatch save too.
    press(&mut rt, Key::Right, Mods::NONE);
    settle(&mut rt);
    assert_ne!(saved(&dir).1.expect("custom").navigation.to_hex(), shown);
    click(&mut rt, "swatch1");
    assert_eq!(
        saved(&dir).1.expect("custom").navigation,
        Rgb(0xe0, 0x1e, 0x5a)
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn escape_closes_only_the_picker() {
    let (mut rt, dir) = prefs("escape");
    let before = frame(&mut rt);
    click(&mut rt, "theme-well-badge");
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);
    assert!(!has_key(&rt, "theme-picker"));
    assert!(has_key(&rt, "prefs"));

    // During a drag, Escape cancels the drag first.
    click(&mut rt, "theme-well-navigation");
    let [x, y, w, h] = info(&rt, "square").expect("square").rect;
    rt.pointer_move(x + w * 0.2, y + h * 0.5);
    rt.pointer_down(x + w * 0.2, y + h * 0.5);
    rt.pointer_move(x + w * 0.8, y + h * 0.6);
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);
    assert!(has_key(&rt, "theme-picker"), "only the drag went");
    assert_eq!(frame(&mut rt), before);
    assert_eq!(field(&rt, "theme-hex-navigation"), "#611f69");
    rt.pointer_up(x + w * 0.8, y + h * 0.6);
    settle(&mut rt);
    assert_eq!(Settings::load(&dir), Settings::default());
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);
    assert!(!has_key(&rt, "theme-picker"));
    assert!(has_key(&rt, "prefs"));

    // A click outside closes the picker only.
    click(&mut rt, "theme-well-badge");
    rt.pointer_move(5.0, 5.0);
    rt.pointer_down(5.0, 5.0);
    rt.pointer_up(5.0, 5.0);
    settle(&mut rt);
    assert!(!has_key(&rt, "theme-picker"));
    assert!(has_key(&rt, "prefs"));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn bad_theme_string_changes_nothing() {
    let (mut rt, dir) = prefs("bad");
    assert!(info(&rt, "theme-apply").expect("apply").disabled);
    retype(&mut rt, "theme-import", "#111111,#222222,#333333");
    press(&mut rt, Key::Enter, Mods::NONE);
    settle(&mut rt);
    assert!(has_key(&rt, "theme-import-error"));
    assert_eq!(Settings::load(&dir), Settings::default());
    assert_eq!(field(&rt, "theme-import"), "#111111,#222222,#333333");
    // The next edit clears the error.
    type_text(&mut rt, ",");
    settle(&mut rt);
    assert!(!has_key(&rt, "theme-import-error"));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn import_applies_and_saves() {
    let (mut rt, dir) = prefs("import");
    retype(&mut rt, "theme-hex-navigation", "#101010");
    retype(&mut rt, "theme-import", "#282A36,#44475A,#50FA7B,#FF5555");
    click(&mut rt, "theme-apply");
    let choice = Settings::load(&dir).shared_theme;
    let custom = choice.custom.expect("custom");
    assert_eq!(custom.navigation, Rgb(0x28, 0x2a, 0x36));
    assert_eq!(custom.badge, Some(Rgb(0xff, 0x55, 0x55)));
    assert_eq!(field(&rt, "theme-hex-navigation"), "#282a36");
    assert_eq!(field(&rt, "theme-import"), "");

    // The replaced one is a tile; a click swaps the two.
    click(&mut rt, "theme-previous");
    assert_eq!(field(&rt, "theme-hex-navigation"), "#101010");
    assert_eq!(Settings::load(&dir).shared_theme.previous, Some(custom));

    rt.update(|_, tx| tx.scroll_into_view("theme-copy".to_string()));
    settle(&mut rt);
    rt.click("theme-copy");
    assert_eq!(
        rt.take_copy_request()
            .as_deref()
            .map(String::from)
            .as_deref(),
        Some("#101010,#1164A3,#007A5A,#E01E5A")
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Tab reaches the tiles, the switch and Copy; Return and Space press.
#[test]
fn tabbed_to_controls_take_return_and_space() {
    let (mut rt, dir) = prefs("press");
    // A click focuses, Tab moves on to the next control.
    click(&mut rt, "theme-jade");
    press(&mut rt, Key::Tab, Mods::NONE);
    settle(&mut rt);
    press(&mut rt, Key::Enter, Mods::NONE);
    settle(&mut rt);
    assert_ne!(saved(&dir).0, ThemeId::Jade, "Return picks a tile");
    press(&mut rt, Key::Tab, Mods::SHIFT);
    press(&mut rt, space(), Mods::NONE);
    settle(&mut rt);
    assert_eq!(saved(&dir).0, ThemeId::Jade, "Space picks a tile");

    retype(&mut rt, "theme-hex-badge", "#123456");
    let filled = || saved(&dir).1.expect("custom").sidebar_filled;
    click(&mut rt, "theme-sidebar-filled");
    assert!(filled());
    press(&mut rt, Key::Enter, Mods::NONE);
    settle(&mut rt);
    assert!(!filled(), "Return flips the switch");
    press(&mut rt, space(), Mods::NONE);
    settle(&mut rt);
    assert!(filled(), "Space flips the switch");

    press(&mut rt, Key::Tab, Mods::NONE);
    settle(&mut rt);
    assert!(info(&rt, "theme-copy").expect("copy").focused);
    for key in [Key::Enter, space()] {
        press(&mut rt, key, Mods::NONE);
        settle(&mut rt);
        assert!(rt.take_copy_request().is_some());
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Two workspaces: the switch shows, and the picker goes when the workspace changes.
#[test]
fn workspace_switch_closes_the_picker() {
    let dir = temp_dir("workspace");
    let mut state = State::demo(None, false, chrono_tz::Tz::UTC, None);
    state.set_settings_dir(dir.clone());
    let mut rt = launch(state, true);
    press(&mut rt, Key::Command(','), Mods::CMD);
    settle(&mut rt);
    click(&mut rt, "theme-one-for-all");
    assert!(Settings::load(&dir).theme_per_workspace);
    click(&mut rt, "theme-well-badge");
    let channel = rt.state.view_state().selected.clone().expect("a channel");
    rt.update(|s, _| s.notification_clicked_in("TDEMO2", &channel, None));
    settle(&mut rt);
    assert_eq!(rt.state.view_state().team_id, "TDEMO2");
    assert!(!has_key(&rt, "theme-picker"));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn keyboard_opens_the_picker_and_steps_it() {
    let (mut rt, dir) = prefs("keys");
    click(&mut rt, "theme-hex-navigation");
    // Back from the field to its well.
    press(&mut rt, Key::Tab, Mods::SHIFT);
    settle(&mut rt);
    assert!(info(&rt, "theme-well-navigation").expect("well").focused);
    press(&mut rt, Key::Enter, Mods::NONE);
    settle(&mut rt);
    assert!(has_key(&rt, "theme-picker"));
    assert!(info(&rt, "square").expect("square").focused, "focus inside");
    press(&mut rt, Key::Left, Mods::NONE);
    settle(&mut rt);
    assert_eq!(saved(&dir).0, ThemeId::Custom);
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);
    assert!(info(&rt, "theme-well-navigation").expect("well").focused);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// The tiles an edit adds wait until the picker closes: nothing under the pointer moves.
#[test]
fn picker_stays_put_during_the_first_drag() {
    let dir = temp_dir("still");
    let mut state = demo_state();
    state.set_settings_dir(dir.clone());
    let size = (740.0, 700.0);
    let mut rt = Runtime::new(state, rusty_slack::ui::view, size, Env::new(true, 1.0));
    rt.on_key = Some(rusty_slack::ui::on_key);
    rt.frame(0.0);
    press(&mut rt, Key::Command(','), Mods::CMD);
    settle(&mut rt);
    click(&mut rt, "theme-well-badge");
    press_and_drag(&mut rt, "theme-hex-badge", 0.5, 0.5);
    assert!(!has_key(&rt, "theme-custom"));
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);
    assert!(has_key(&rt, "theme-custom"), "shown once closed");
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Presses in the open picker's square at `(fx, fy)` of it, drags a point and lets go: the
/// square stays where it opened, so the colour follows the pointer alone.
fn press_and_drag(rt: &mut Runtime<State>, hex_key: &str, fx: f32, fy: f32) {
    let square = |rt: &Runtime<State>| info(rt, "square").expect("square").rect;
    let channels = |rt: &Runtime<State>| {
        let hex = field(rt, hex_key);
        [1, 3, 5].map(|i| i32::from(u8::from_str_radix(&hex[i..i + 2], 16).expect("hex")))
    };
    let at = square(rt);
    let (x, y) = (at[0] + at[2] * fx, at[1] + at[3] * fy);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    settle(rt);
    assert_eq!(square(rt), at, "pressed");
    let pressed = channels(rt);
    rt.pointer_move(x + 1.0, y);
    settle(rt);
    assert_eq!(square(rt), at, "dragged");
    let moved = channels(rt);
    assert!(
        pressed.iter().zip(moved).all(|(a, b)| (a - b).abs() <= 8),
        "{pressed:?} to {moved:?}"
    );
    rt.pointer_up(x + 1.0, y);
    settle(rt);
    assert_eq!(square(rt), at, "released");
}

/// The press takes the "too light" note away, and the pane, scrolled to its end, moves.
#[test]
fn picker_stays_put_when_the_note_goes() {
    let (mut rt, dir) = prefs("note");
    retype(&mut rt, "theme-hex-navigation", "#f2c744");
    assert!(has_key(&rt, "theme-darkened-note"));
    rt.wheel(600.0, 400.0, -5000.0);
    settle(&mut rt);
    click(&mut rt, "theme-well-navigation");
    press_and_drag(&mut rt, "theme-hex-navigation", 0.5, 0.9);
    assert!(!has_key(&rt, "theme-darkened-note"));
    std::fs::remove_dir_all(&dir).unwrap();
}

/// The press clears another field's error line, above the well of the open picker.
#[test]
fn picker_stays_put_when_an_error_line_goes() {
    let (mut rt, dir) = prefs("error-line");
    retype(&mut rt, "theme-hex-navigation", "#12");
    assert!(has_key(&rt, "theme-hex-error-navigation"));
    click(&mut rt, "theme-well-badge");
    press_and_drag(&mut rt, "theme-hex-badge", 0.5, 0.5);
    assert!(!has_key(&rt, "theme-hex-error-navigation"));
    std::fs::remove_dir_all(&dir).unwrap();
}

fn space() -> Key {
    Key::Text(" ".into())
}

/// The picker is gone, Preferences is not, and a well opens it again inside `size` view points.
fn assert_closed_then_reopens(rt: &mut Runtime<State>, size: (f32, f32)) {
    assert!(!has_key(rt, "theme-picker"));
    assert!(has_key(rt, "prefs"));
    click(rt, "theme-well-badge");
    let [x, y, w, h] = info(rt, "theme-picker").expect("picker").rect;
    assert!(
        x >= 0.0 && y >= 0.0 && x + w <= size.0 && y + h <= size.1,
        "{:?} in {size:?}",
        [x, y, w, h]
    );
}

#[test]
fn a_window_resize_closes_the_picker() {
    let (mut rt, dir) = prefs("resize");
    click(&mut rt, "theme-well-badge");
    rt.set_viewport((1200.0, 650.0), 1.0);
    settle(&mut rt);
    assert_closed_then_reopens(&mut rt, (1200.0, 650.0));
    // Going back to the old size does not bring a closed picker back.
    rt.set_viewport((1200.0, 800.0), 1.0);
    settle(&mut rt);
    assert!(!has_key(&rt, "theme-picker"));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_zoom_change_closes_the_picker() {
    let (mut rt, dir) = prefs("zoom");
    click(&mut rt, "theme-well-badge");
    press(&mut rt, Key::Command('='), Mods::CMD);
    settle(&mut rt);
    assert_eq!(rt.state.zoom_percent(), 110);
    assert_closed_then_reopens(&mut rt, (1200.0 / 1.1, 800.0 / 1.1));
    std::fs::remove_dir_all(&dir).unwrap();
}
