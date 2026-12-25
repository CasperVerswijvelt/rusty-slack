//! The sidebar and thread widths are remembered, and channel sorting is also in Preferences.
//! Headless, on demo data.

use crate::support;
use rune::{Key, Mods, Runtime};
use rusty_slack::ui::{self, State, theme};
use slack_core::{Settings, Sort};
use std::path::{Path, PathBuf};
use support::{demo_state, has_key, info, launch, press, settle, wait};

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("rs-widths-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// A start with the settings saved in `dir`, in a window `width` wide.
fn start(dir: &Path, width: f32) -> Runtime<State> {
    let mut state = demo_state();
    state.load_settings(dir);
    let mut rt = launch(state, true);
    rt.poll = Some(ui::poll);
    rt.set_viewport((width, 800.0), 1.0);
    settle(&mut rt);
    rt
}

fn width(rt: &Runtime<State>, pane: &str) -> f32 {
    info(rt, pane).expect(pane).rect[2]
}

fn saved(dir: &Path) -> (Option<u32>, Option<u32>) {
    let s = Settings::load(dir);
    (s.sidebar_width, s.thread_width)
}

fn written(dir: &Path) -> bool {
    dir.join("settings.json").exists()
}

fn forget(dir: &Path) {
    std::fs::remove_file(dir.join("settings.json")).unwrap();
}

fn open_thread(rt: &mut Runtime<State>) {
    rt.click("CDEMOGEN");
    wait(rt, "the channel", |s| {
        s.view_state().selected.as_deref() == Some("CDEMOGEN")
    });
    let root = rt
        .state
        .view_state()
        .messages
        .iter()
        .find(|m| m.reply_count > 0)
        .expect("a thread root")
        .ts
        .clone();
    rt.click(&format!("replies-{root}"));
    wait(rt, "the thread", |s| s.view_state().thread.is_some());
}

/// Drags `grip` by `dx`, checking that nothing is written while it is held.
fn drag(rt: &mut Runtime<State>, dir: &Path, grip: &str, dx: f32) {
    let (x, y) = rt.find(grip).expect(grip);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    for i in 1..=4 {
        rt.pointer_move(x + dx * i as f32 / 4.0, y);
        rt.frame(1.0 / 60.0);
    }
    assert!(!written(dir), "written during the drag");
    rt.pointer_up(x + dx, y);
    settle(rt);
}

fn double_click(rt: &mut Runtime<State>, key: &str) {
    let (x, y) = rt.find(key).expect(key);
    for _ in 0..2 {
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
    }
    settle(rt);
}

#[test]
fn a_drag_saves_once_when_it_ends() {
    let dir = temp_dir("drag");
    let mut rt = start(&dir, 1400.0);
    drag(&mut rt, &dir, "sidebar-grip", 40.0);
    let w = width(&rt, "sidebar-pane");
    assert_eq!(saved(&dir), (Some(w as u32), None));
    forget(&dir);
    settle(&mut rt);
    assert!(!written(&dir), "written again");

    open_thread(&mut rt);
    drag(&mut rt, &dir, "inspector-grip", -60.0);
    let t = width(&rt, "inspector-pane");
    assert!(t > theme::THREAD_W, "{t}");
    assert_eq!(saved(&dir), (Some(w as u32), Some(t as u32)));
    // A zoom step writes the same settings: the widths stay.
    press(&mut rt, Key::Command('='), Mods::CMD);
    settle(&mut rt);
    let s = Settings::load(&dir);
    assert_eq!(s.zoom_percent, 110);
    assert_eq!(
        (s.sidebar_width, s.thread_width),
        (Some(w as u32), Some(t as u32))
    );
}

#[test]
fn a_double_click_reset_saves_none() {
    let dir = temp_dir("reset");
    let s = Settings {
        sidebar_width: Some(350),
        ..Settings::default()
    };
    s.save(&dir).unwrap();
    let mut rt = start(&dir, 1400.0);
    assert_eq!(width(&rt, "sidebar-pane"), 350.0);
    double_click(&mut rt, "sidebar-grip");
    assert_eq!(width(&rt, "sidebar-pane"), theme::SIDEBAR_W.round());
    assert_eq!(saved(&dir).0, None);
}

/// Rune reports a reset only when the drawn width changes, also in the window that leaves the
/// thread exactly its default width.
#[test]
fn a_double_click_reset_sticks_where_the_window_leaves_the_default_width() {
    let dir = temp_dir("narrow-reset");
    let s = Settings {
        thread_width: Some(500),
        ..Settings::default()
    };
    s.save(&dir).unwrap();
    let mut rt = start(&dir, 1135.0);
    open_thread(&mut rt);
    let narrow = width(&rt, "inspector-pane");
    assert!((narrow - theme::THREAD_W).abs() <= 1.0, "{narrow}");
    double_click(&mut rt, "inspector-grip");
    assert_eq!(saved(&dir).1, None);
    rt.set_viewport((1600.0, 800.0), 1.0);
    settle(&mut rt);
    assert_eq!(width(&rt, "inspector-pane"), theme::THREAD_W);

    let mut rt = start(&dir, 1600.0);
    open_thread(&mut rt);
    assert_eq!(width(&rt, "inspector-pane"), theme::THREAD_W);
}

/// With the sidebar closed, a card a little too narrow cuts the reset itself short of the
/// default: it still saves the default.
#[test]
fn a_double_click_reset_the_window_cuts_short_saves_the_default() {
    let dir = temp_dir("cut-reset");
    let s = Settings {
        thread_width: Some(500),
        ..Settings::default()
    };
    s.save(&dir).unwrap();
    let mut rt = start(&dir, 1600.0);
    open_thread(&mut rt);
    press(&mut rt, Key::Command('d'), Mods::CMD | Mods::SHIFT);
    rt.set_viewport((790.0, 800.0), 1.0);
    settle(&mut rt);
    assert!(!has_key(&rt, "sidebar-grip"), "the sidebar is closed");
    let narrow = width(&rt, "inspector-pane");
    assert!(narrow < theme::THREAD_W, "{narrow}");
    double_click(&mut rt, "inspector-grip");
    assert_eq!(saved(&dir).1, None);
    rt.set_viewport((1600.0, 800.0), 1.0);
    settle(&mut rt);
    assert_eq!(width(&rt, "inspector-pane"), theme::THREAD_W);
}

#[test]
fn a_restart_gives_the_widths_limited_to_the_window() {
    let dir = temp_dir("restart");
    let s = Settings {
        sidebar_width: Some(320),
        thread_width: Some(640),
        ..Settings::default()
    };
    s.save(&dir).unwrap();
    let mut rt = start(&dir, 1600.0);
    assert_eq!(width(&rt, "sidebar-pane"), 320.0);
    open_thread(&mut rt);
    assert_eq!(width(&rt, "inspector-pane"), 640.0);

    // A smaller window draws it narrower, beside messages at their minimum.
    rt.set_viewport((1200.0, 800.0), 1.0);
    settle(&mut rt);
    let narrow = width(&rt, "inspector-pane");
    assert!((theme::THREAD_MIN_W..640.0).contains(&narrow), "{narrow}");
    assert!(width(&rt, "channel-header") >= theme::CHANNEL_MIN_W);
    assert_eq!(saved(&dir), (Some(320), Some(640)));
    rt.set_viewport((1600.0, 800.0), 1.0);
    settle(&mut rt);
    assert_eq!(width(&rt, "inspector-pane"), 640.0);

    // A restart in the small window too.
    let mut rt = start(&dir, 1200.0);
    open_thread(&mut rt);
    assert_eq!(width(&rt, "inspector-pane"), narrow);
    assert!(width(&rt, "channel-header") >= theme::CHANNEL_MIN_W);
    // A drag there saves what it was dragged to.
    forget(&dir);
    drag(&mut rt, &dir, "inspector-grip", 60.0);
    let t = width(&rt, "inspector-pane");
    assert_eq!(saved(&dir), (Some(320), Some(t as u32)));
}

#[test]
fn a_thread_dragged_past_what_fits_ends_beside_the_messages() {
    let dir = temp_dir("past");
    let mut rt = start(&dir, 1150.0);
    open_thread(&mut rt);
    drag(&mut rt, &dir, "inspector-grip", -900.0);
    let t = width(&rt, "inspector-pane");
    assert!(width(&rt, "channel-header") >= theme::CHANNEL_MIN_W, "{t}");
    // What it was dragged to is kept for a window it fits in.
    assert!(saved(&dir).1.is_some_and(|w| w as f32 > t), "{t}");
}

/// The radio labelled `label` reads as checked to assistive technology.
fn picked(rt: &Runtime<State>, label: &str) -> bool {
    rt.accessibility_tree()
        .nodes
        .iter()
        .any(|(_, n)| n.label() == Some(label) && format!("{:?}", n.toggled()) == "Some(True)")
}

/// The sidebar's channel names, top to bottom.
fn channels(rt: &Runtime<State>) -> Vec<String> {
    let v = rt.state.view_state();
    let section = v.sections.iter().find(|s| s.id == "LDEMOCHAN").unwrap();
    section.rows.iter().map(|r| r.id.clone()).collect()
}

#[test]
fn the_sort_rows_change_the_order() {
    let dir = temp_dir("sort");
    let mut rt = start(&dir, 1200.0);
    assert_eq!(rt.state.view_state().sort, Sort::Alphabetical);
    let before = channels(&rt);
    press(&mut rt, Key::Command(','), Mods::CMD);
    rt.click("prefs-nav-sidebar");
    settle(&mut rt);
    assert!(picked(&rt, "Alphabetical") && !picked(&rt, "Recent activity"));
    rt.click("prefs-sort-recent");
    wait(&mut rt, "the new order", |s| {
        s.view_state().sort == Sort::Recent
    });
    assert!(picked(&rt, "Recent activity") && !picked(&rt, "Alphabetical"));
    assert_ne!(channels(&rt), before);
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);
    assert!(!has_key(&rt, "prefs"));
}
