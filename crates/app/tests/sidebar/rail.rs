//! The workspace rail: tiles, switching, the menu and signing out. Headless, on the demo's two
//! workspaces.

use rune::{ElementInfo, Env, Key, Mods, Runtime};
use rusty_slack::ui::{self, State};
use slack_core::{ActivityFilter, Command, LaterTab, RailTab, Settings, Status, ViewKind};

use crate::support;
use std::sync::{PoisonError, RwLock};
use support::{press, wait};

/// Reduce Motion is one global switch: the test that turns it on runs alone.
static MOTION: RwLock<()> = RwLock::new(());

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
    let _motion = MOTION.read().unwrap_or_else(PoisonError::into_inner);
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
    let _motion = MOTION.read().unwrap_or_else(PoisonError::into_inner);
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
    let _motion = MOTION.read().unwrap_or_else(PoisonError::into_inner);
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().to_path_buf();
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
}

#[test]
fn ctrl_tab_cycles_workspaces() {
    let _motion = MOTION.read().unwrap_or_else(PoisonError::into_inner);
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
    let _motion = MOTION.read().unwrap_or_else(PoisonError::into_inner);
    let mut rt = runtime();
    // The active one shows neither dot nor count. The other has mentions: the count wins.
    assert!(find(&rt, "rail-dot-TDEMO").is_none());
    assert!(find(&rt, "rail-badge-TDEMO").is_none());
    assert!(find(&rt, "rail-badge-TDEMO2").is_some());
    // The hidden workspace has an unread channel and no mention left: the dot.
    rt.update(|s, _| {
        s.edit_view_in("TDEMO2", |v| {
            v.later_due = 0;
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
    let _motion = MOTION.read().unwrap_or_else(PoisonError::into_inner);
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
    let _motion = MOTION.read().unwrap_or_else(PoisonError::into_inner);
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
    let _motion = MOTION.read().unwrap_or_else(PoisonError::into_inner);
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
    let _motion = MOTION.read().unwrap_or_else(PoisonError::into_inner);
    let mut rt = loaded();
    let name = rt.state.view_state().self_name.clone();
    let avatar = find(&rt, "rail-self").expect("avatar");
    assert_eq!(avatar.role, "button");
    assert!(avatar.focusable);
    let said = avatar.label.expect("a name");
    assert!(said.starts_with(&name), "{said}");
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
    let _motion = MOTION.read().unwrap_or_else(PoisonError::into_inner);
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
        ["prefs", "shortcuts", "move-up", "move-down", "signout"]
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
        [
            "signin",
            "prefs",
            "shortcuts",
            "move-up",
            "move-down",
            "signout"
        ]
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
    let _motion = MOTION.read().unwrap_or_else(PoisonError::into_inner);
    let mut rt = loaded();
    rt.on_key = Some(ui::on_key);
    support::arrow_to(&mut rt, "/rail/", "rail-self");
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
    support::arrow_to(&mut rt, "/rail/", "rail-self");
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
    let _motion = MOTION.read().unwrap_or_else(PoisonError::into_inner);
    let mut rt = loaded();
    rt.click("rail-self");
    frames(&mut rt, 2);
    rt.click("profile-menu-profile");
    wait(&mut rt, "the profile", |s| {
        let v = s.view_state();
        v.full_profile.as_ref().is_some_and(|p| p.is_self)
    });
    assert!(find(&rt, "profile-menu").is_none());
    assert!(find(&rt, "profile-pane").is_some());
    // Not loaded yet: nothing to open.
    press(&mut rt, Key::Escape, Mods::NONE);
    wait(&mut rt, "the profile gone", |s| {
        s.view_state().full_profile.is_none()
    });
    rt.state.edit_view(|v| v.self_id = None);
    rt.invalidate();
    rt.click("rail-self");
    frames(&mut rt, 2);
    assert!(find(&rt, "profile-menu-profile").unwrap().disabled);
}

/// Preferences on Navigation.
fn navigation(rt: &mut Runtime<State>) {
    press(rt, Key::Command(','), Mods::CMD);
    rt.click("prefs-nav-navigation");
    frames(rt, 30);
}

fn close_prefs(rt: &mut Runtime<State>) {
    press(rt, Key::Escape, Mods::NONE);
    frames(rt, 30);
}

/// Ctrl+digit on macOS, Alt elsewhere.
fn digit(rt: &mut Runtime<State>, d: char) {
    let mods = if cfg!(target_os = "macos") {
        CTRL
    } else {
        Mods::ALT
    };
    press(rt, Key::Command(d), mods);
    frames(rt, 3);
}

fn page_down(rt: &mut Runtime<State>) {
    let mods = if cfg!(target_os = "macos") {
        CTRL
    } else {
        Mods::CMD
    };
    press(rt, Key::PageDown, mods);
    frames(rt, 3);
}

fn filled(rt: &Runtime<State>, tab: &str) -> bool {
    let fill = find(rt, &format!("rail-tile-{tab}")).expect(tab).fill;
    fill.a > 0.0
}

/// Waits for the view of `want` (none is Home), then for the rail to select `tab`.
fn on(rt: &mut Runtime<State>, want: Option<ViewKind>, tab: &str) {
    wait(rt, tab, move |s| {
        let v = s.view_state();
        let shown = v.view.as_ref().map(|d| d.kind);
        shown.or(v.side.as_ref().map(|d| d.kind)) == want
    });
    assert!(filled(rt, tab), "{tab} is selected");
}

fn top(rt: &Runtime<State>, k: &str) -> f32 {
    find(rt, k).expect(k).rect[1]
}

#[test]
fn a_hidden_tab_is_listed_under_more_and_skipped_by_the_keys() {
    let _motion = MOTION.read().unwrap_or_else(PoisonError::into_inner);
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().to_path_buf();
    let mut rt = runtime();
    rt.on_key = Some(ui::on_key);
    rt.state.set_settings_dir(dir.clone());
    navigation(&mut rt);
    // Home stays on the rail: its check box is disabled, not its row.
    let home = find(&rt, "nav-tab-home").unwrap();
    assert!(home.disabled && home.rect[2] < 20.0, "{:?}", home.rect);
    assert!(find(&rt, "nav-up-home").unwrap().disabled);
    assert!(find(&rt, "nav-down-files").unwrap().disabled);
    rt.click("nav-tab-dms");
    frames(&mut rt, 30);
    assert!(find(&rt, "rail-DMs").is_none());
    assert_eq!(Settings::load(&dir).rail_hidden, [RailTab::Dms]);
    close_prefs(&mut rt);

    rt.click("rail-tile-More");
    frames(&mut rt, 3);
    assert!(top(&rt, "more-dms") < top(&rt, "more-unreads"));
    rt.click("more-dms");
    wait(&mut rt, "the DMs list", |s| {
        s.view_state().side.as_ref().map(|d| d.kind) == Some(ViewKind::Dms)
    });
    frames(&mut rt, 30);
    assert!(filled(&rt, "More") && !filled(&rt, "Home"));
    // From the hidden tab to the next shown one, and on past it from Home.
    let activity = Some(ViewKind::Activity(ActivityFilter::All));
    for (want, tab) in [
        (activity, "Activity"),
        (Some(ViewKind::Later(LaterTab::InProgress)), "Later"),
        (Some(ViewKind::Files), "Files"),
        (None, "Home"),
        (activity, "Activity"), // DMs is skipped.
    ] {
        page_down(&mut rt);
        on(&mut rt, want, tab);
    }
    // Its own key still opens it.
    digit(&mut rt, '2');
    on(&mut rt, Some(ViewKind::Dms), "More");
    // Hiding the open tab keeps its view.
    navigation(&mut rt);
    rt.click("nav-tab-dms");
    frames(&mut rt, 30);
    rt.click("nav-tab-dms");
    frames(&mut rt, 30);
    let side = rt.state.view_state().side.as_ref().map(|d| d.kind);
    assert_eq!(side, Some(ViewKind::Dms));
}

#[test]
fn a_hidden_activity_badge_shows_on_more_and_its_item() {
    let _motion = MOTION.read().unwrap_or_else(PoisonError::into_inner);
    let mut rt = runtime();
    wait(&mut rt, "activity to count", |s| {
        s.view_state().activity_unread > 0
    });
    assert!(find(&rt, "rail-activity-badge").is_some());
    assert!(find(&rt, "rail-more-badge").is_none());
    navigation(&mut rt);
    rt.click("nav-tab-activity");
    frames(&mut rt, 30);
    close_prefs(&mut rt);
    assert!(find(&rt, "rail-activity-badge").is_none());
    assert!(find(&rt, "rail-more-badge").is_some());
    rt.click("rail-tile-More");
    frames(&mut rt, 3);
    assert!(find(&rt, "more-activity-badge").is_some());
}

#[test]
fn moved_tabs_glide_and_land_at_once_with_reduce_motion() {
    let _motion = MOTION.write().unwrap_or_else(PoisonError::into_inner);
    for reduced in [false, true] {
        let mut rt = runtime();
        rt.set_system_reduced_motion(reduced);
        navigation(&mut rt);
        let (home, row) = (top(&rt, "rail-Home"), top(&rt, "nav-row-home"));
        let dms = top(&rt, "rail-DMs");
        rt.click("nav-down-home");
        frames(&mut rt, 4);
        let mid = top(&rt, "rail-Home");
        if reduced {
            assert!((mid - dms).abs() < 0.5, "at once: {home} {mid} {dms}");
        } else {
            assert!(mid > home + 0.5 && mid < dms - 0.5, "{home} {mid} {dms}");
        }
        // The pane's rows would cross: they land at once.
        let now = top(&rt, "nav-row-home");
        assert!(now > row + 20.0, "reduced {reduced}: {row} {now}");
        frames(&mut rt, 30);
        assert!((top(&rt, "rail-Home") - dms).abs() < 0.5);
        assert!((top(&rt, "rail-DMs") - home).abs() < 0.5);
        rt.set_system_reduced_motion(false);
    }
}

fn menu_move(rt: &mut Runtime<State>, team: &str, way: &str) {
    rt.click(&format!("workspace-tile-{team}"));
    frames(rt, 30);
    rt.click(&format!("workspace-menu-move-{way}"));
    frames(rt, 30);
}

#[test]
fn a_moved_workspace_keeps_its_place_through_a_sign_out() {
    let _motion = MOTION.read().unwrap_or_else(PoisonError::into_inner);
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().to_path_buf();
    let mut rt = runtime();
    rt.state.set_settings_dir(dir.clone());
    rt.click("workspace-tile-TDEMO");
    frames(&mut rt, 30);
    assert!(find(&rt, "workspace-menu-move-up").unwrap().disabled);
    rt.click("workspace-menu-move-down");
    frames(&mut rt, 30);
    assert_eq!(teams(&rt), ["TDEMO2", "TDEMO"]);
    assert_eq!(rt.state.view_state().team_id, "TDEMO", "still active");
    assert_eq!(active(&rt), 1);
    assert!(top(&rt, "workspace-tile-TDEMO2") < top(&rt, "workspace-tile-TDEMO"));
    assert_eq!(Settings::load(&dir).workspace_order, ["TDEMO2", "TDEMO"]);
    press(&mut rt, Key::Command('1'), Mods::CMD);
    assert_eq!(rt.state.view_state().team_id, "TDEMO2");
    press(&mut rt, Key::Tab, CTRL);
    assert_eq!(rt.state.view_state().team_id, "TDEMO");
    // Sign out of the first tile, then add it again: it comes back first.
    press(&mut rt, Key::Command('1'), Mods::CMD);
    rt.click("workspace-tile-TDEMO2");
    frames(&mut rt, 30);
    rt.click("workspace-menu-signout");
    frames(&mut rt, 2);
    rt.click("sign-out-confirm-signout");
    wait(&mut rt, "it gone", |s| s.workspace_teams().0 == ["TDEMO"]);
    frames(&mut rt, 30);
    rt.click("workspace-tile-TDEMO");
    frames(&mut rt, 30);
    assert!(find(&rt, "workspace-menu-move-up").is_none(), "only one");
    press(&mut rt, Key::Escape, Mods::NONE);
    rt.update(|s, _| s.add_second_demo());
    wait(&mut rt, "it back in front", |s| {
        s.workspace_teams().0 == ["TDEMO2", "TDEMO"]
    });
    assert_eq!(rt.state.view_state().team_id, "TDEMO", "still active");
    // And back down by the menu of the other one.
    press(&mut rt, Key::Command('1'), Mods::CMD);
    menu_move(&mut rt, "TDEMO2", "down");
    assert_eq!(teams(&rt), ["TDEMO", "TDEMO2"]);
}

/// [`loaded`] with the commands run, so a press opens its view.
fn live() -> Runtime<State> {
    let state = State::demo(None, false, chrono_tz::Tz::UTC, None);
    let mut rt = Runtime::new(state, ui::view, (1200.0, 800.0), Env::new(true, 1.0));
    rt.on_key = Some(ui::on_key);
    rt.frame(0.0);
    wait(&mut rt, "your profile and presence", |s| {
        let v = s.view_state();
        v.self_presence.is_some() && !v.self_name.is_empty()
    });
    rt
}

/// The reader's node of element `key`.
fn node(rt: &Runtime<State>, key: &str) -> rune::a11y::Node {
    let nodes = rt.accessibility_tree().nodes.into_iter();
    let found = nodes.map(|(_, n)| n).find(|n| n.author_id() == Some(key));
    found.unwrap_or_else(|| panic!("{key} not in the tree"))
}

#[test]
fn a_rail_item_is_one_tab_stop_and_the_open_one_is_selected() {
    let _motion = MOTION.read().unwrap_or_else(PoisonError::into_inner);
    let mut rt = live();
    // One Tab stop: the arrows go over every item, top to bottom.
    support::arrow_to(&mut rt, "/rail/", "workspace-tile-TDEMO");
    let mut stops: Vec<String> = Vec::new();
    for _ in 0..20 {
        let key = support::focused_key(&rt).expect("an item");
        if stops.contains(&key) {
            break;
        }
        stops.push(key);
        press(&mut rt, Key::Down, Mods::NONE);
    }
    assert_eq!(
        stops,
        [
            "workspace-tile-TDEMO",
            "workspace-tile-TDEMO2",
            "rail-tile-Home",
            "rail-tile-DMs",
            "rail-tile-Activity",
            "rail-tile-Later",
            "rail-tile-Files",
            "rail-tile-More",
            "rail-create",
            "rail-self",
        ]
    );
    assert_eq!(node(&rt, "rail-tile-Home").is_selected(), Some(true));
    assert_eq!(node(&rt, "rail-tile-DMs").is_selected(), Some(false));
    // Opening a tab by keyboard leaves the focus on it, and it says it is the open one.
    support::arrow_to(&mut rt, "/rail/", "rail-tile-DMs");
    press(&mut rt, Key::Text(" ".into()), Mods::NONE);
    on(&mut rt, Some(ViewKind::Dms), "DMs");
    frames(&mut rt, 3);
    assert_eq!(support::focused_key(&rt).as_deref(), Some("rail-tile-DMs"));
    assert_eq!(node(&rt, "rail-tile-DMs").is_selected(), Some(true));
}

#[test]
fn a_press_on_the_caption_opens_the_tab_as_the_tile_does() {
    let _motion = MOTION.read().unwrap_or_else(PoisonError::into_inner);
    let mut rt = live();
    let caption = rt
        .elements()
        .into_iter()
        .find(|e| e.text.as_deref() == Some("DMs") && e.path.contains("/rail/"))
        .expect("the caption")
        .rect;
    let (x, y) = (caption[0] + caption[2] / 2.0, caption[1] + caption[3] / 2.0);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    frames(&mut rt, 1);
    on(&mut rt, Some(ViewKind::Dms), "DMs");
}

#[test]
fn activity_says_its_count_and_you_your_state() {
    let _motion = MOTION.read().unwrap_or_else(PoisonError::into_inner);
    let mut rt = loaded();
    wait(&mut rt, "activity to count", |s| {
        s.view_state().activity_unread > 0
    });
    frames(&mut rt, 2);
    let n = rt.state.view_state().activity_unread;
    let name = |rt: &Runtime<State>, key: &str| node(rt, key).label().map(str::to_string);
    assert_eq!(
        name(&rt, "rail-tile-Activity"),
        Some(format!("Activity, {n} unread"))
    );
    let you = rt.state.view_state().self_name.clone();
    rt.state.edit_view(|v| v.dnd_badge = true);
    rt.invalidate();
    frames(&mut rt, 2);
    let said = name(&rt, "rail-self").expect("your name");
    assert!(said.starts_with(&format!("{you}, ")), "{said}");
    assert!(said.ends_with(", notifications paused"), "{said}");
}

#[test]
fn esc_in_the_more_menu_returns_to_the_more_button() {
    let tmp = tempfile::tempdir().unwrap();
    let mut rt = runtime();
    rt.on_key = Some(ui::on_key);
    rt.state.set_settings_dir(tmp.path().to_path_buf());
    navigation(&mut rt);
    rt.click("nav-tab-dms");
    frames(&mut rt, 30);
    close_prefs(&mut rt);
    frames(&mut rt, 30);
    rt.click("rail-tile-More");
    frames(&mut rt, 30);
    assert_eq!(support::focused_key(&rt).as_deref(), Some("more-dms"));
    press(&mut rt, Key::Escape, Mods::NONE);
    frames(&mut rt, 30);
    assert!(find(&rt, "rail-more-menu").is_none());
    assert_eq!(support::focused_key(&rt).as_deref(), Some("rail-tile-More"));
}

/// The tabs on the rail, top down.
fn rail_tabs(rt: &Runtime<State>) -> Vec<&'static str> {
    let names = ["Home", "DMs", "Activity", "Later", "Files", "More"];
    let drawn = |n: &&str| find(rt, &format!("rail-{n}")).is_some();
    names.into_iter().filter(drawn).collect()
}

/// No workspace tile, the add tile among them, is half drawn.
fn assert_whole_tiles(rt: &Runtime<State>, at: &str) {
    for key in ["workspace-tile-TDEMO", "workspace-tile-TDEMO2", "rail-add"] {
        let e = find(rt, key).expect("a tile");
        let seen = e.visible[3];
        assert!(seen < 0.5 || seen > e.rect[3] - 0.5, "{at}: {key} {seen}");
    }
}

/// Every tab on the rail is drawn whole: its tile and its name end above the + button.
fn assert_whole(rt: &Runtime<State>, at: &str) {
    let scroll = find(rt, "rail-scroll").expect("the rail").rect;
    let create = find(rt, "rail-create").expect("create").rect;
    assert!(scroll[1] + scroll[3] <= create[1] + 0.5, "{at}");
    for name in rail_tabs(rt) {
        let item = find(rt, &format!("rail-{name}")).expect("drawn").rect;
        let tile = find(rt, &format!("rail-tile-{name}")).expect("tile").rect;
        // The item ends in empty padding; the tile and the name under it are above that.
        let drawn = item[1] + item[3] - 14.0;
        assert!(
            drawn >= tile[1] + tile[3] && drawn <= scroll[1] + scroll[3] + 0.5,
            "{at}: {name}"
        );
    }
}

fn sized(w: f32, h: f32) -> Runtime<State> {
    let mut rt = runtime();
    rt.set_viewport((w, h), 1.0);
    frames(&mut rt, 2);
    rt
}

#[test]
fn a_low_window_folds_whole_tabs_under_more() {
    let _motion = MOTION.read().unwrap_or_else(PoisonError::into_inner);
    let usual = rail_tabs(&sized(1200.0, 800.0));
    assert_eq!(usual, ["Home", "DMs", "Activity", "Later", "Files", "More"]);
    let smallest = sized(732.0, 540.0);
    assert_eq!(rail_tabs(&smallest), ["Home", "DMs", "Activity", "More"]);
    assert_whole_tiles(&smallest, "the smallest window");
    let mut folds = std::collections::BTreeSet::new();
    let mut rt = sized(1200.0, 800.0);
    for h in (390..=800).rev().step_by(7) {
        rt.set_viewport((1200.0, h as f32), 1.0);
        frames(&mut rt, 2);
        assert_whole(&rt, &format!("{h}"));
        assert_whole_tiles(&rt, &format!("{h}"));
        let tabs = rail_tabs(&rt);
        assert!(
            tabs.starts_with(&["Home"]) && tabs.ends_with(&["More"]),
            "{h}"
        );
        folds.insert(tabs.len());
    }
    assert!(folds.len() > 3, "one tab at a time: {folds:?}");
    // With no room for Home and More the rail keeps every tab and scrolls.
    let short = sized(1200.0, 340.0);
    assert_eq!(rail_tabs(&short), usual);
    assert!(short.scroll_max_f64("rail-scroll").unwrap().1 > 1.0);
}

#[test]
fn a_folded_tab_is_in_the_more_menu_and_selects_more() {
    let _motion = MOTION.read().unwrap_or_else(PoisonError::into_inner);
    let mut rt = runtime();
    rt.click("rail-tile-Later");
    wait(&mut rt, "the Later list", |s| {
        let side = s.view_state().side.as_ref();
        matches!(side.map(|d| d.kind), Some(ViewKind::Later(_)))
    });
    frames(&mut rt, 30);
    let selected = |rt: &Runtime<State>, k: &str| {
        let label = find(rt, k).expect("tile").label;
        (rt.accessibility_tree().nodes.into_iter())
            .any(|(_, n)| n.is_selected() == Some(true) && n.label().map(str::to_owned) == label)
    };
    // Resizing lands at once: no tab is leaving or gliding a frame later.
    rt.set_viewport((1200.0, 440.0), 1.0);
    // One frame lays the window out, the next folds.
    frames(&mut rt, 2);
    let leaving: Vec<String> = (rt.elements().into_iter())
        .filter(|e| e.exiting && e.path.contains("/rail"))
        .map(|e| e.path)
        .collect();
    assert_eq!(leaving, Vec::<String>::new());
    let at = find(&rt, "rail-More").expect("More").rect;
    frames(&mut rt, 30);
    assert_eq!(find(&rt, "rail-More").expect("More").rect, at);
    assert_eq!(rail_tabs(&rt), ["Home", "DMs", "More"]);
    assert!(selected(&rt, "rail-tile-More"), "as for a hidden tab");
    rt.click("rail-tile-More");
    frames(&mut rt, 2);
    for key in ["more-activity", "more-later", "more-files"] {
        assert!(find(&rt, key).is_some(), "{key}");
    }
    assert!(find(&rt, "more-dms").is_none());
}
