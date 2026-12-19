//! The workspace rail: tiles, switching, the menu and signing out. Headless, on the demo's two
//! workspaces.

use rune::{ElementInfo, Env, Key, KeyEvent, Mods, Runtime};
use rusty_slack::ui::{self, State};
use slack_core::{Command, Settings, Status};
use std::time::{Duration, Instant};

fn runtime() -> Runtime<State> {
    let mut state = State::demo(None, false, chrono_tz::Tz::UTC, None);
    state.record_commands();
    let mut rt = Runtime::new(state, ui::view, (1200.0, 800.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(1.0 / 60.0);
    rt
}

fn frames(rt: &mut Runtime<State>, n: usize) {
    for _ in 0..n {
        rt.frame(1.0 / 60.0);
    }
}

fn key(rt: &mut Runtime<State>, key: Key, mods: Mods) {
    rt.key(KeyEvent { key, mods });
    rt.frame(1.0 / 60.0);
}

fn find(rt: &Runtime<State>, k: &str) -> Option<ElementInfo> {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(k) && !e.exiting)
}

fn active(rt: &Runtime<State>) -> usize {
    rt.state.workspace_teams().1
}

fn teams(rt: &Runtime<State>) -> Vec<String> {
    rt.state.workspace_teams().0
}

const CTRL: Mods = Mods {
    ctrl: true,
    ..Mods::NONE
};
const CTRL_SHIFT: Mods = Mods {
    ctrl: true,
    shift: true,
    ..Mods::NONE
};

fn wait_for(rt: &mut Runtime<State>, what: &str, done: impl Fn(&State) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !done(&rt.state) {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(10));
        rt.update(|s, _| s.refresh());
    }
    frames(rt, 3);
}

#[test]
fn demo_shows_two_workspace_tiles() {
    let rt = runtime();
    let first = find(&rt, "workspace-tile-TDEMO").expect("first tile");
    let second = find(&rt, "workspace-tile-TDEMO2").expect("second tile");
    let add = find(&rt, "rail-add").expect("add tile");
    // Stacked from the top at one pitch, the "+" directly under the last one, Home below.
    assert!((second.rect[1] - first.rect[1] - 38.0 * 1.25).abs() < 0.5);
    assert!((add.rect[1] - second.rect[1] - 38.0 * 1.25).abs() < 0.5);
    assert_eq!(first.rect[0], second.rect[0]);
    assert!(find(&rt, "rail-Home").unwrap().rect[1] > add.rect[1]);
    // Only the active one has the ring.
    assert!(find(&rt, "tile-ring-TDEMO").is_some());
    assert!(find(&rt, "tile-ring-TDEMO2").is_none());
}

#[test]
fn clicking_a_tile_switches_and_the_active_tile_opens_the_menu() {
    let mut rt = runtime();
    rt.click("workspace-tile-TDEMO2");
    frames(&mut rt, 2);
    assert_eq!(active(&rt), 1);
    assert!(
        find(&rt, "workspace-menu").is_none(),
        "a switch opens no menu"
    );
    assert!(find(&rt, "tile-ring-TDEMO2").is_some());
    rt.click("workspace-tile-TDEMO2");
    frames(&mut rt, 2);
    assert!(find(&rt, "workspace-menu").is_some());
}

#[test]
fn cmd_number_switches_workspace() {
    let dir = std::env::temp_dir().join(format!("rusty-slack-rail-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut rt = runtime();
    rt.state.set_settings_dir(dir.clone());
    key(&mut rt, Key::Command('2'), Mods::CMD);
    assert_eq!(active(&rt), 1);
    assert_eq!(rt.state.view_state().team_id, "TDEMO2");
    assert_eq!(Settings::load(&dir).active_team.as_deref(), Some("TDEMO2"));
    key(&mut rt, Key::Command('1'), Mods::CMD);
    assert_eq!(active(&rt), 0);
    assert_eq!(Settings::load(&dir).active_team.as_deref(), Some("TDEMO"));
    // A number past the last workspace does nothing.
    key(&mut rt, Key::Command('3'), Mods::CMD);
    assert_eq!(active(&rt), 0);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn ctrl_tab_cycles_workspaces() {
    let mut rt = runtime();
    key(&mut rt, Key::Tab, CTRL);
    assert_eq!(active(&rt), 1);
    key(&mut rt, Key::Tab, CTRL);
    assert_eq!(active(&rt), 0, "wraps");
    key(&mut rt, Key::Tab, CTRL_SHIFT);
    assert_eq!(active(&rt), 1, "backwards wraps");
    key(&mut rt, Key::Tab, CTRL_SHIFT);
    assert_eq!(active(&rt), 0);
}

#[test]
fn other_workspace_unread_shows_dot() {
    let mut rt = runtime();
    // The main one has mentions: the count wins over the dot. So does the second.
    assert!(find(&rt, "rail-dot-TDEMO").is_none());
    let badge = find(&rt, "rail-badge-TDEMO").expect("mention badge");
    assert!(badge.rect[2] >= 12.0 * 1.25 - 0.5);
    assert!(find(&rt, "rail-badge-TDEMO2").is_some());
    // The hidden workspace has an unread channel and no mention left: the dot.
    rt.update(|s, _| {
        s.edit_view_in("TDEMO2", |v| {
            for row in v.sections.iter_mut().flat_map(|s| &mut s.rows) {
                row.mentions = 0;
            }
        })
    });
    frames(&mut rt, 2);
    assert!(find(&rt, "rail-dot-TDEMO2").is_some());
    assert!(find(&rt, "rail-badge-TDEMO2").is_none());
    // Reading everything takes the dot away.
    rt.update(|s, _| {
        s.edit_view_in("TDEMO2", |v| {
            for row in v.sections.iter_mut().flat_map(|s| &mut s.rows) {
                row.unread = false;
            }
        })
    });
    frames(&mut rt, 2);
    assert!(find(&rt, "rail-dot-TDEMO2").is_none());
}

#[test]
fn sign_out_removes_tile_and_activates_next() {
    let mut rt = runtime();
    rt.click("workspace-tile-TDEMO");
    frames(&mut rt, 2);
    assert!(find(&rt, "workspace-menu").is_some());
    rt.click("workspace-menu-signout");
    frames(&mut rt, 2);
    assert!(find(&rt, "workspace-menu").is_none() || find(&rt, "sign-out-confirm").is_some());
    assert!(find(&rt, "sign-out-confirm").is_some(), "asks first");
    assert_eq!(
        teams(&rt).len(),
        2,
        "nothing is signed out before the confirm"
    );
    // Cancel keeps it.
    rt.click("sign-out-confirm-cancel");
    frames(&mut rt, 30);
    assert!(find(&rt, "sign-out-confirm").is_none());
    assert_eq!(teams(&rt).len(), 2);

    rt.click("workspace-tile-TDEMO");
    frames(&mut rt, 2);
    rt.click("workspace-menu-signout");
    frames(&mut rt, 2);
    rt.click("sign-out-confirm-signout");
    assert!(rt.state.sent_commands().contains(&Command::SignOut));
    wait_for(&mut rt, "the first workspace gone", |s| {
        s.workspace_teams().0 == ["TDEMO2"]
    });
    assert_eq!(active(&rt), 0);
    assert_eq!(rt.state.view_state().team_id, "TDEMO2");
    assert!(find(&rt, "workspace-tile-TDEMO").is_none());
    assert!(find(&rt, "workspace-tile-TDEMO2").is_some());

    // The last one leads to the sign-in screen.
    rt.click("workspace-tile-TDEMO2");
    frames(&mut rt, 2);
    rt.click("workspace-menu-signout");
    frames(&mut rt, 2);
    rt.click("sign-out-confirm-signout");
    wait_for(&mut rt, "no workspace left", |s| {
        s.workspace_teams().0.is_empty()
    });
    assert!(find(&rt, "sign-in-screen").is_some());
}

#[test]
fn auth_failure_in_one_workspace_keeps_others() {
    let mut rt = runtime();
    key(&mut rt, Key::Command('2'), Mods::CMD);
    rt.state
        .edit_view(|v| v.status = Status::SignedOut { by_user: false });
    frames(&mut rt, 3);
    assert_eq!(teams(&rt), ["TDEMO", "TDEMO2"]);
    assert!(
        find(&rt, "sign-in-screen").is_none(),
        "the others stay usable"
    );
    let face = find(&rt, "tile-face-TDEMO2").expect("tile");
    let other = find(&rt, "tile-face-TDEMO").expect("tile");
    assert!(
        face.opacity < other.opacity,
        "the signed-out tile is dimmed"
    );
    // Its menu offers Sign in again; a healthy one does not.
    rt.click("workspace-tile-TDEMO2");
    frames(&mut rt, 2);
    assert!(find(&rt, "workspace-menu-signin").is_some());
    // The add flow is not available in the demo: the item is disabled.
    assert!(find(&rt, "workspace-menu-signin").unwrap().disabled);
    // Back to the healthy workspace: no such item.
    key(&mut rt, Key::Escape, Mods::NONE);
    frames(&mut rt, 30);
    key(&mut rt, Key::Command('1'), Mods::CMD);
    rt.click("workspace-tile-TDEMO");
    frames(&mut rt, 2);
    assert!(find(&rt, "workspace-menu").is_some());
    assert!(find(&rt, "workspace-menu-signin").is_none());
}

#[test]
fn add_workspace_disabled_in_demo() {
    let mut rt = runtime();
    let add = find(&rt, "rail-add").expect("add tile");
    assert!(add.disabled);
    rt.click("rail-add");
    frames(&mut rt, 2);
    assert!(
        !rt.state.signing_in(),
        "the helper never starts in the demo"
    );
}
