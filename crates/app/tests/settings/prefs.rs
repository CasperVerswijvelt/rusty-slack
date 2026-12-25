//! Cmd+, Preferences: opens, applies and saves a pick. Headless, on demo data.

use crate::support;
use rune::{Env, Key, Mods, Runtime};
use rusty_slack::login::LoginItems;
use rusty_slack::ui::{self, State};
use slack_core::{
    Command, Days, DownloadFolder, Level, LoginState, Settings, ThemeId, TrayCommand, not_installed,
};
use std::sync::{Arc, Mutex};
use support::{count, demo_runtime_keys, has_key, has_text, info, press, settle, type_text, wait};

fn temp_dir(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("rs-prefs-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn cmd_comma_opens_prefs() {
    let mut rt = demo_runtime_keys();
    assert!(!has_key(&rt, "prefs"));
    press(&mut rt, Key::Command(','), Mods::CMD);
    assert!(has_key(&rt, "prefs"));
    assert!(rt.state.overlay_open());
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);
    assert!(!has_key(&rt, "prefs"), "Esc closed it");
    // A modal over it: Cmd+K does not open the search menu behind it.
    press(&mut rt, Key::Command(','), Mods::CMD);
    press(&mut rt, Key::Command('k'), Mods::CMD);
    assert!(!has_key(&rt, "search-menu"));
}

#[test]
fn cmd_comma_opens_appearance_first_then_the_last_section() {
    let mut rt = demo_runtime_keys();
    press(&mut rt, Key::Command(','), Mods::CMD);
    assert!(has_key(&rt, "prefs-appearance"));
    rt.click("prefs-nav-general");
    settle(&mut rt);
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);
    press(&mut rt, Key::Command(','), Mods::CMD);
    settle(&mut rt);
    assert!(has_key(&rt, "prefs-general"));
    assert!(!has_key(&rt, "prefs-appearance"));
}

#[test]
fn zoom_control_changes_saves_and_stops_at_both_ends() {
    let dir = temp_dir("zoom");
    let mut rt = demo_runtime_keys();
    rt.state.set_settings_dir(dir.clone());
    press(&mut rt, Key::Command(','), Mods::CMD);
    let off = |rt: &rune::Runtime<State>, k: &str| info(rt, k).expect(k).disabled;
    // Each press zooms the window, so the control moves: bring it back into view.
    let click = |rt: &mut rune::Runtime<State>, k: &str| {
        rt.update(|_, tx| tx.scroll_into_view(k.to_string()));
        settle(rt);
        rt.click(k);
        settle(rt);
    };
    assert!(has_text(&rt, "100%"));
    assert!(off(&rt, "prefs-zoom-reset"), "already the default");

    click(&mut rt, "prefs-zoom-in");
    assert_eq!(rt.state.zoom_percent(), 110);
    assert_eq!(Settings::load(&dir).zoom_percent, 110);
    assert!(has_text(&rt, "110%"));
    // A zoom key while it is open.
    press(&mut rt, Key::Command('='), Mods::CMD);
    settle(&mut rt);
    assert!(has_text(&rt, "125%"));

    click(&mut rt, "prefs-zoom-reset");
    assert_eq!(Settings::load(&dir).zoom_percent, 100);

    for _ in 0..5 {
        click(&mut rt, "prefs-zoom-in");
    }
    assert_eq!(rt.state.zoom_percent(), 200);
    assert!(off(&rt, "prefs-zoom-in"));
    assert!(!off(&rt, "prefs-zoom-out"));
    for _ in 0..10 {
        click(&mut rt, "prefs-zoom-out");
    }
    assert_eq!(rt.state.zoom_percent(), 50);
    assert_eq!(Settings::load(&dir).zoom_percent, 50);
    assert!(off(&rt, "prefs-zoom-out"));
    assert!(!off(&rt, "prefs-zoom-in"));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn cmd_comma_ignored_on_sign_in() {
    let state = State::new(None, None, chrono_tz::Tz::UTC);
    let mut rt = Runtime::new(state, ui::view, (1200.0, 800.0), Env::new(true, 1.0));
    rt.on_key = Some(ui::on_key);
    rt.frame(0.0);
    rt.frame(1.0 / 60.0);
    press(&mut rt, Key::Command(','), Mods::CMD);
    assert!(!rt.state.overlay_open());
    assert!(!has_key(&rt, "prefs"));
}

#[test]
fn picking_theme_saves_settings() {
    let dir = temp_dir("pick");
    let mut rt = demo_runtime_keys();
    rt.state.set_settings_dir(dir.clone());
    press(&mut rt, Key::Command(','), Mods::CMD);

    rt.click("theme-jade");
    rt.frame(1.0 / 60.0);
    assert_eq!(Settings::load(&dir).shared_theme.theme, ThemeId::Jade);

    std::fs::remove_dir_all(&dir).unwrap();
}

/// Preferences open on Notifications, on the demo (no settings dir writes).
fn open_notifications() -> rune::Runtime<State> {
    let mut rt = demo_runtime_keys();
    wait(&mut rt, "sections", |s| s.view_state().sections_editable);
    press(&mut rt, Key::Command(','), Mods::CMD);
    rt.click("prefs-nav-notifications");
    settle(&mut rt);
    rt
}

/// Scrolls the pane down to its last section.
fn scroll_to_sound(rt: &mut rune::Runtime<State>) {
    for _ in 0..5 {
        rt.wheel(700.0, 400.0, -300.0);
        rt.frame(1.0 / 60.0);
    }
    settle(rt);
}

fn last(rt: &rune::Runtime<State>) -> Option<&Command> {
    rt.state.sent_commands().last()
}

#[test]
fn prefs_has_notifications_pane() {
    let mut rt = demo_runtime_keys();
    press(&mut rt, Key::Command(','), Mods::CMD);
    assert!(has_key(&rt, "prefs-nav-appearance"));
    assert!(has_key(&rt, "prefs-nav-notifications"));
    assert!(!has_key(&rt, "prefs-notifications"));
    rt.click("prefs-nav-notifications");
    settle(&mut rt);
    assert!(has_key(&rt, "prefs-notifications"));
    for key in [
        "notif-level-everything",
        "prefs-keywords",
        "notif-days",
        "notif-mute-sounds",
    ] {
        assert!(has_key(&rt, key), "{key}");
    }
}

#[test]
fn level_radio_sets_global_level() {
    let mut rt = open_notifications();
    rt.click("notif-level-everything");
    assert_eq!(last(&rt), Some(&Command::SetGlobalLevel(Level::Everything)));
    rt.click("notif-level-nothing");
    assert_eq!(last(&rt), Some(&Command::SetGlobalLevel(Level::Nothing)));
    wait(&mut rt, "the level applied", |s| {
        s.view_state().notify_pane.global == Level::Nothing
    });
}

#[test]
fn keywords_save_on_enter() {
    let mut rt = open_notifications();
    rt.click("prefs-keywords");
    press(&mut rt, Key::Command('a'), Mods::CMD);
    type_text(&mut rt, "deploy, outage");
    assert_eq!(count(&rt, |c| matches!(c, Command::SetKeywords { .. })), 0);
    press(&mut rt, Key::Enter, Mods::NONE);
    assert_eq!(
        last(&rt),
        Some(&Command::SetKeywords {
            text: "deploy, outage".into()
        })
    );
    // The blur after Enter does not send it twice.
    scroll_to_sound(&mut rt);
    rt.click("notif-mute-sounds");
    assert_eq!(count(&rt, |c| matches!(c, Command::SetKeywords { .. })), 1);
}

#[test]
fn schedule_weekdays_saves() {
    let mut rt = open_notifications();
    rt.click("notif-days");
    rt.click("notif-days-weekdays");
    let Some(Command::SetSchedule(s)) = last(&rt).cloned() else {
        panic!("no schedule sent");
    };
    assert!(s.enabled);
    assert_eq!(s.days, Days::Weekdays);
    wait(&mut rt, "the schedule", |s| {
        s.view_state().notify_pane.schedule.enabled
    });
    settle(&mut rt);
    // A time pick keeps the days and changes the hour.
    rt.click("notif-from");
    rt.click("notif-from-2-0");
    let Some(Command::SetSchedule(s)) = last(&rt).cloned() else {
        panic!("no schedule sent");
    };
    assert_eq!((s.days, s.end), (Days::Weekdays, (2, 0)));
}

#[test]
fn mute_sounds_toggle_saves() {
    let mut rt = open_notifications();
    scroll_to_sound(&mut rt);
    rt.click("notif-mute-sounds");
    assert_eq!(last(&rt), Some(&Command::SetMuteSounds(true)));
}

/// Pixels of the message pane that look like the yellow highlight.
fn yellow(rt: &mut rune::Runtime<State>) -> usize {
    let (_, _, rgba) = rt
        .capture_subtree_pixels("pane")
        .expect("pane pixels")
        .to_rgba()
        .expect("rgba");
    rgba.chunks(4)
        .filter(|p| {
            let (r, g, b) = (p[0] as i32, p[1] as i32, p[2] as i32);
            r >= g && g > b + 25 && r > b + 40
        })
        .count()
}

#[test]
fn keyword_is_highlighted_in_row() {
    let mut rt = demo_runtime_keys();
    wait(&mut rt, "rows", |s| {
        s.view_state()
            .messages
            .iter()
            .any(|m| !m.keyword_hits.is_empty())
    });
    let with = yellow(&mut rt);
    // Clear the keywords in Preferences.
    press(&mut rt, Key::Command(','), Mods::CMD);
    rt.click("prefs-nav-notifications");
    settle(&mut rt);
    rt.click("prefs-keywords");
    press(&mut rt, Key::Command('a'), Mods::CMD);
    press(&mut rt, Key::Backspace, Mods::NONE);
    press(&mut rt, Key::Enter, Mods::NONE);
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);
    wait(&mut rt, "no hits", |s| {
        s.view_state()
            .messages
            .iter()
            .all(|m| m.keyword_hits.is_empty())
    });
    let without = yellow(&mut rt);
    assert!(with > without + 100, "{with} highlighted vs {without}");
}

#[test]
fn closing_prefs_saves_keywords() {
    let mut rt = open_notifications();
    rt.click("prefs-keywords");
    press(&mut rt, Key::Command('a'), Mods::CMD);
    type_text(&mut rt, "deploy");
    assert_eq!(count(&rt, |c| matches!(c, Command::SetKeywords { .. })), 0);
    // Esc in the field closes without an Enter or a blur first.
    press(&mut rt, Key::Escape, Mods::NONE);
    assert!(!rt.state.overlay_open());
    assert_eq!(
        last(&rt),
        Some(&Command::SetKeywords {
            text: "deploy".into()
        })
    );
}

#[test]
fn general_switch_turns_the_tray_icon_off_and_on() {
    let mut rt = demo_runtime_keys();
    let tray = rusty_slack::tray::RecordingTray::default();
    rt.state.set_tray_sink(std::sync::Arc::new(tray.clone()));
    rt.state.tray_ready();
    press(&mut rt, Key::Command(','), Mods::CMD);
    rt.click("prefs-nav-general");
    settle(&mut rt);
    rt.click("prefs-tray-icon");
    settle(&mut rt);
    assert_eq!(tray.history().last(), Some(&None));
    rt.click("prefs-tray-icon");
    settle(&mut rt);
    assert!(tray.history().last().unwrap().is_some());
}

#[test]
fn workspace_menu_preferences_opens_them() {
    let mut rt = demo_runtime_keys();
    rt.click("workspace-tile-TDEMO");
    settle(&mut rt);
    rt.click("workspace-menu-prefs");
    settle(&mut rt);
    assert!(has_key(&rt, "prefs"));
    assert!(!has_key(&rt, "workspace-menu"));
}

#[test]
fn tray_preferences_reopens_a_closed_window_on_them() {
    let mut rt = demo_runtime_keys();
    rt.state.window_closed();
    rt.update(|s, tx| s.tray_command(TrayCommand::Preferences, tx));
    settle(&mut rt);
    assert!(!rt.state.is_window_closed());
    assert!(has_key(&rt, "prefs"));
}

#[cfg(target_os = "macos")]
#[test]
fn app_menu_settings_opens_once_and_leaves_an_open_page_alone() {
    let item = ui::settings_menu_item(true);
    // The window sees Cmd+, first, so the key and the menu never both run.
    assert!(item.is_keys_first());
    assert!(item.key_equivalent_shortcut().is_some());
    let mut rt = demo_runtime_keys();
    rt.state.window_closed();
    let pick = |rt: &mut Runtime<State>| {
        let item = item.clone();
        rt.update(move |s, tx| {
            item.invoke(s, tx);
        });
        settle(rt);
    };
    pick(&mut rt);
    assert!(!rt.state.is_window_closed());
    assert!(has_key(&rt, "prefs-appearance"));
    rt.click("prefs-nav-general");
    settle(&mut rt);
    pick(&mut rt);
    assert!(has_key(&rt, "prefs-general"), "still open, same section");
    assert!(!ui::settings_menu_item(false).is_enabled(), "signed out");
}

/// Preferences > General on a demo whose default folder is `<dir>/Downloads`, saving settings
/// into `dir`.
fn download_prefs(dir: &std::path::Path) -> Runtime<State> {
    let downloads = dir.join("Downloads");
    std::fs::create_dir_all(&downloads).unwrap();
    let state = State::demo(None, false, chrono_tz::Tz::UTC, Some(downloads));
    let mut rt = support::launch(state, true);
    rt.state.set_settings_dir(dir.to_path_buf());
    press(&mut rt, Key::Command(','), Mods::CMD);
    rt.click("prefs-nav-general");
    settle(&mut rt);
    rt
}

fn pick_folder(rt: &mut Runtime<State>, path: Option<std::path::PathBuf>) {
    rt.click("prefs-download-change");
    rt.frame(1.0 / 60.0);
    rt.resolve_file_dialog(path).expect("a folder dialog");
    rt.frame(1.0 / 60.0);
    settle(rt);
}

/// The folder is checked on a thread of its own: draws until `key` shows.
fn wait_key(rt: &mut Runtime<State>, key: &str) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while !has_key(rt, key) {
        assert!(std::time::Instant::now() < deadline, "no {key}");
        std::thread::sleep(std::time::Duration::from_millis(10));
        rt.invalidate();
        settle(rt);
    }
}

/// `path` as the pane writes it: under the home folder (Windows keeps temp there) it starts `~`.
fn shown(path: &std::path::Path) -> String {
    DownloadFolder::new(Some(path.into())).row(false).path
}

#[test]
fn picking_a_download_folder_shows_and_saves_it() {
    let dir = temp_dir("folder-pick");
    let mut rt = download_prefs(&dir);
    assert!(!has_key(&rt, "prefs-download-reset"), "the default");
    let chosen = dir.join("Work");
    std::fs::create_dir_all(&chosen).unwrap();
    pick_folder(&mut rt, Some(chosen.clone()));
    assert_eq!(Settings::load(&dir).download_dir, Some(chosen.clone()));
    assert!(has_text(&rt, &shown(&chosen)));
    assert!(has_key(&rt, "prefs-download-reset"));
    assert!(!has_key(&rt, "prefs-download-note"));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn cancelling_the_folder_dialog_changes_nothing() {
    let dir = temp_dir("folder-cancel");
    let mut rt = download_prefs(&dir);
    pick_folder(&mut rt, None);
    assert_eq!(Settings::load(&dir).download_dir, None);
    assert!(has_text(&rt, &shown(&dir.join("Downloads"))));
    assert!(!has_key(&rt, "prefs-download-reset"));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn the_download_folder_goes_back_to_the_default() {
    let dir = temp_dir("folder-reset");
    let mut rt = download_prefs(&dir);
    pick_folder(&mut rt, Some(dir.join("Work")));
    rt.click("prefs-download-reset");
    settle(&mut rt);
    assert_eq!(Settings::load(&dir).download_dir, None);
    assert!(has_text(&rt, &shown(&dir.join("Downloads"))));
    assert!(!has_key(&rt, "prefs-download-reset"));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_bad_folder_is_noted_after_a_pick_and_when_the_pane_shows() {
    let dir = temp_dir("folder-bad");
    let mut rt = download_prefs(&dir);
    let chosen = dir.join("Work");
    pick_folder(&mut rt, Some(chosen.clone()));
    wait_key(&mut rt, "prefs-download-note");
    assert_eq!(
        Settings::load(&dir).download_dir,
        Some(chosen.clone()),
        "kept"
    );
    // It is back: the next look says so.
    std::fs::create_dir_all(&chosen).unwrap();
    rt.click("prefs-nav-appearance");
    settle(&mut rt);
    rt.click("prefs-nav-general");
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while has_key(&rt, "prefs-download-note") {
        assert!(std::time::Instant::now() < deadline, "the note stayed");
        std::thread::sleep(std::time::Duration::from_millis(10));
        rt.invalidate();
        settle(&mut rt);
    }
    // Gone again, seen when Preferences reopens on this pane.
    std::fs::remove_dir_all(&chosen).unwrap();
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);
    press(&mut rt, Key::Command(','), Mods::CMD);
    wait_key(&mut rt, "prefs-download-note");
    std::fs::remove_dir_all(&dir).unwrap();
}

/// The system's login item, kept in memory.
struct FakeLogin {
    state: Mutex<LoginState>,
    /// A change is refused and leaves the state as it was.
    refuses: bool,
}

impl LoginItems for FakeLogin {
    fn status(&self) -> LoginState {
        self.state.lock().unwrap().clone()
    }

    fn set(&self, on: bool) -> Result<(), String> {
        if self.refuses {
            return Err("no".to_string());
        }
        *self.state.lock().unwrap() = if on { LoginState::On } else { LoginState::Off };
        Ok(())
    }

    fn open_settings(&self) {}
}

/// Preferences > General with `items` as the system's login item.
fn login_prefs(items: Result<Arc<dyn LoginItems>, String>) -> Runtime<State> {
    let mut rt = demo_runtime_keys();
    rt.state.set_login_items(items);
    press(&mut rt, Key::Command(','), Mods::CMD);
    rt.click("prefs-nav-general");
    settle(&mut rt);
    rt
}

fn fake_login(state: LoginState, refuses: bool) -> Arc<FakeLogin> {
    Arc::new(FakeLogin {
        state: Mutex::new(state),
        refuses,
    })
}

/// The switch reads `on` and takes a press. The system is asked on a thread of its own: draws
/// until then.
fn wait_switch(rt: &mut Runtime<State>, on: bool) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
    loop {
        let toggled = rt
            .accessibility_tree()
            .nodes
            .iter()
            .find(|(_, n)| n.label() == Some("Start at login"))
            .map(|(_, n)| format!("{:?}", n.toggled()));
        let enabled = info(rt, "prefs-login").is_some_and(|i| !i.disabled);
        if enabled && toggled == Some(format!("Some({})", if on { "True" } else { "False" })) {
            return;
        }
        assert!(std::time::Instant::now() < deadline, "not {on}");
        std::thread::sleep(std::time::Duration::from_millis(10));
        rt.invalidate();
        settle(rt);
    }
}

#[test]
fn the_switch_shows_the_system_state() {
    let fake = fake_login(LoginState::On, false);
    let mut rt = login_prefs(Ok(fake.clone()));
    wait_switch(&mut rt, true);
    rt.click("prefs-login");
    wait_switch(&mut rt, false);
    assert_eq!(fake.status(), LoginState::Off);
    assert!(!has_key(&rt, "prefs-login-note"));
}

#[test]
fn a_failed_change_flips_back_and_says_so() {
    let mut rt = login_prefs(Ok(fake_login(LoginState::Off, true)));
    wait_switch(&mut rt, false);
    rt.click("prefs-login");
    wait_key(&mut rt, "prefs-login-note");
    wait_switch(&mut rt, false);
}

#[test]
fn a_removed_login_item_shows_after_focus() {
    let fake = fake_login(LoginState::On, false);
    let mut rt = login_prefs(Ok(fake.clone()));
    wait_switch(&mut rt, true);
    *fake.state.lock().unwrap() = LoginState::Off;
    rt.window_focus(false);
    rt.window_focus(true);
    wait_switch(&mut rt, false);
}

#[test]
fn a_dev_build_draws_it_disabled() {
    let exe = std::path::Path::new("/src/target/debug/rusty-slack");
    let why = not_installed("linux", true, exe).unwrap();
    let rt = login_prefs(Err(why.to_string()));
    assert!(info(&rt, "prefs-login").unwrap().disabled);
    assert!(has_text(&rt, why));
}
