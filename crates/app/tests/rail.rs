//! The workspace rail: tiles, switching, the menu and signing out. Headless, on the demo's two
//! workspaces.

use rune::{ElementInfo, Env, Key, Mods, Runtime};
use rusty_slack::ui::{self, State};
use slack_core::{Command, Settings, Status};

mod support;
use support::{press, wait};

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

#[test]
fn demo_shows_two_workspace_tiles() {
    let rt = runtime();
    let first = find(&rt, "workspace-tile-TDEMO").expect("first tile");
    let second = find(&rt, "workspace-tile-TDEMO2").expect("second tile");
    let add = find(&rt, "rail-add").expect("add tile");
    // Stacked in order, the "+" under the last one, Home below.
    assert!(second.rect[1] > first.rect[1]);
    assert!(add.rect[1] > second.rect[1]);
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
    press(&mut rt, Key::Command('2'), Mods::CMD);
    assert_eq!(active(&rt), 1);
    assert_eq!(rt.state.view_state().team_id, "TDEMO2");
    assert_eq!(Settings::load(&dir).active_team.as_deref(), Some("TDEMO2"));
    press(&mut rt, Key::Command('1'), Mods::CMD);
    assert_eq!(active(&rt), 0);
    assert_eq!(Settings::load(&dir).active_team.as_deref(), Some("TDEMO"));
    // A number past the last workspace does nothing.
    press(&mut rt, Key::Command('3'), Mods::CMD);
    assert_eq!(active(&rt), 0);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn ctrl_tab_cycles_workspaces() {
    let mut rt = runtime();
    press(&mut rt, Key::Tab, CTRL);
    assert_eq!(active(&rt), 1);
    press(&mut rt, Key::Tab, CTRL);
    assert_eq!(active(&rt), 0, "wraps");
    press(&mut rt, Key::Tab, CTRL_SHIFT);
    assert_eq!(active(&rt), 1, "backwards wraps");
    press(&mut rt, Key::Tab, CTRL_SHIFT);
    assert_eq!(active(&rt), 0);
}

#[test]
fn other_workspace_unread_shows_dot() {
    let mut rt = runtime();
    // The active one shows neither dot nor count. The other has mentions: the count wins.
    assert!(find(&rt, "rail-dot-TDEMO").is_none());
    assert!(find(&rt, "rail-badge-TDEMO").is_none());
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
    // The app menu's "Settings…" and the tray's signed-in entries follow this.
    assert!(rt.state.signed_in());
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
    wait(&mut rt, "the first workspace gone", |s| {
        s.workspace_teams().0 == ["TDEMO2"]
    });
    assert_eq!(active(&rt), 0);
    assert!(rt.state.signed_in(), "one workspace left");
    assert_eq!(rt.state.view_state().team_id, "TDEMO2");
    assert!(find(&rt, "workspace-tile-TDEMO").is_none());
    assert!(find(&rt, "workspace-tile-TDEMO2").is_some());

    // The last one leads to the sign-in screen.
    rt.click("workspace-tile-TDEMO2");
    frames(&mut rt, 2);
    rt.click("workspace-menu-signout");
    frames(&mut rt, 2);
    rt.click("sign-out-confirm-signout");
    wait(&mut rt, "no workspace left", |s| {
        s.workspace_teams().0.is_empty()
    });
    assert!(find(&rt, "sign-in-screen").is_some());
    assert!(!rt.state.signed_in());
}

#[test]
fn auth_failure_in_one_workspace_keeps_others() {
    let mut rt = runtime();
    press(&mut rt, Key::Command('2'), Mods::CMD);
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
    press(&mut rt, Key::Escape, Mods::NONE);
    frames(&mut rt, 30);
    press(&mut rt, Key::Command('1'), Mods::CMD);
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

/// The rows of the open menu keyed `menu`, top to bottom.
fn menu_rows(rt: &Runtime<State>, menu: &str) -> Vec<String> {
    let prefix = format!("{menu}-");
    let mut rows: Vec<(f32, String)> = rt
        .elements()
        .into_iter()
        .filter(|e| !e.exiting)
        .filter_map(|e| Some((e.rect[1], e.key?.strip_prefix(&prefix)?.to_string())))
        .filter(|(_, k)| !["header", "presence", "list", "status-emoji"].contains(&k.as_str()))
        .collect();
    rows.sort_by(|a, b| a.0.total_cmp(&b.0));
    rows.into_iter().map(|(_, k)| k).collect()
}

fn loaded() -> Runtime<State> {
    let mut rt = runtime();
    wait(&mut rt, "your profile and presence", |s| {
        let v = s.view_state();
        v.self_presence.is_some() && !v.self_name.is_empty()
    });
    rt
}

#[test]
fn avatar_opens_profile_menu() {
    let mut rt = loaded();
    let name = rt.state.view_state().self_name.clone();
    let avatar = find(&rt, "rail-self").expect("avatar");
    assert_eq!(avatar.role, "button");
    assert!(avatar.focusable);
    assert_eq!(avatar.label.as_deref(), Some(name.as_str()));
    rt.click("rail-self");
    frames(&mut rt, 30);
    let menu = find(&rt, "profile-menu").expect("menu").rect;
    let avatar = find(&rt, "rail-self").expect("avatar").rect;
    assert!(
        menu[0] >= avatar[0] + avatar[2],
        "beside: {menu:?} {avatar:?}"
    );
    assert!(
        (menu[1] + menu[3] - (avatar[1] + avatar[3])).abs() < 1.0,
        "bottom aligned: {menu:?} {avatar:?}"
    );
    assert!(find(&rt, "workspace-menu").is_none());
    // A second press closes.
    rt.click("rail-self");
    frames(&mut rt, 30);
    assert!(find(&rt, "profile-menu").is_none());
}

#[test]
fn each_menu_has_its_items() {
    let mut rt = loaded();
    rt.click("rail-self");
    frames(&mut rt, 30);
    assert_eq!(
        menu_rows(&rt, "profile-menu"),
        [
            "status",
            "away",
            "pause",
            "separator-1",
            "profile",
            "prefs",
            "separator-2",
            "signout"
        ]
    );
    press(&mut rt, Key::Escape, Mods::NONE);
    frames(&mut rt, 30);
    rt.click("workspace-tile-TDEMO");
    frames(&mut rt, 30);
    assert!(find(&rt, "profile-menu").is_none());
    assert_eq!(
        menu_rows(&rt, "workspace-menu"),
        ["prefs", "shortcuts", "signout"]
    );
    press(&mut rt, Key::Escape, Mods::NONE);
    frames(&mut rt, 30);
    // A session Slack ended: "Sign in again" leads both.
    rt.state
        .edit_view(|v| v.status = Status::SignedOut { by_user: false });
    rt.invalidate();
    frames(&mut rt, 3);
    rt.click("workspace-tile-TDEMO");
    frames(&mut rt, 30);
    assert_eq!(
        menu_rows(&rt, "workspace-menu"),
        ["signin", "prefs", "shortcuts", "signout"]
    );
    press(&mut rt, Key::Escape, Mods::NONE);
    frames(&mut rt, 30);
    rt.click("rail-self");
    frames(&mut rt, 30);
    assert_eq!(menu_rows(&rt, "profile-menu")[0], "signin");
}

/// Tab until the focused element is `key`; fails after `most` presses.
fn tab_to(rt: &mut Runtime<State>, key: &str, most: usize) {
    for _ in 0..most {
        if support::focused_key(rt).as_deref() == Some(key) {
            return;
        }
        press(rt, Key::Tab, Mods::NONE);
    }
    panic!("Tab never reached {key}");
}

#[test]
fn profile_menu_works_by_keyboard() {
    let mut rt = loaded();
    rt.on_key = Some(ui::on_key);
    tab_to(&mut rt, "rail-self", 300);
    press(&mut rt, Key::Enter, Mods::NONE);
    frames(&mut rt, 2);
    assert!(find(&rt, "profile-menu").is_some());
    // The first item has the focus; Tab goes through the rest, in order, and round.
    assert_eq!(
        support::focused_key(&rt).as_deref(),
        Some("profile-menu-status")
    );
    for key in ["away", "pause", "profile", "prefs", "signout", "status"] {
        press(&mut rt, Key::Tab, Mods::NONE);
        assert_eq!(
            support::focused_key(&rt),
            Some(format!("profile-menu-{key}"))
        );
    }
    press(&mut rt, Key::Escape, Mods::NONE);
    frames(&mut rt, 30);
    assert!(find(&rt, "profile-menu").is_none());
    assert_eq!(support::focused_key(&rt).as_deref(), Some("rail-self"));
    // Enter runs the focused item.
    press(&mut rt, Key::Enter, Mods::NONE);
    tab_to(&mut rt, "profile-menu-away", 10);
    press(&mut rt, Key::Enter, Mods::NONE);
    frames(&mut rt, 30);
    assert!(find(&rt, "profile-menu").is_none());
    wait(&mut rt, "away", |s| s.view_state().self_away);
    // The pause rows too, and Esc hands the focus back to the avatar.
    tab_to(&mut rt, "rail-self", 300);
    press(&mut rt, Key::Enter, Mods::NONE);
    tab_to(&mut rt, "profile-menu-pause", 10);
    press(&mut rt, Key::Enter, Mods::NONE);
    frames(&mut rt, 2);
    assert!(find(&rt, "pause-menu").is_some());
    press(&mut rt, Key::Escape, Mods::NONE);
    frames(&mut rt, 30);
    assert_eq!(support::focused_key(&rt).as_deref(), Some("rail-self"));
    press(&mut rt, Key::Enter, Mods::NONE);
    tab_to(&mut rt, "profile-menu-pause", 10);
    press(&mut rt, Key::Enter, Mods::NONE);
    // The pause rows take the arrows, as every menu of this kind.
    press(&mut rt, Key::Down, Mods::NONE);
    press(&mut rt, Key::Enter, Mods::NONE);
    wait(&mut rt, "the pause", |s| s.view_state().dnd_badge);
}

#[test]
fn profile_menu_opens_own_profile() {
    let mut rt = loaded();
    rt.click("rail-self");
    frames(&mut rt, 2);
    rt.click("profile-menu-profile");
    wait(&mut rt, "the profile", |s| s.view_state().profile.is_some());
    assert!(find(&rt, "profile-menu").is_none());
    // Your own card: it offers the status, and sits beside the avatar.
    let card = find(&rt, "profile-set-status").expect("own card").rect;
    let avatar = find(&rt, "rail-self").unwrap().rect;
    assert!(card[0] >= avatar[0] + avatar[2], "{card:?} {avatar:?}");
    assert!(card[1] + card[3] <= 800.0, "{card:?}");
    // Not loaded yet: nothing to open.
    press(&mut rt, Key::Escape, Mods::NONE);
    wait(&mut rt, "the card gone", |s| {
        s.view_state().profile.is_none()
    });
    rt.state.edit_view(|v| v.self_id = None);
    rt.invalidate();
    rt.click("rail-self");
    frames(&mut rt, 2);
    assert!(find(&rt, "profile-menu-profile").unwrap().disabled);
}
