//! The macOS menu bar, and the menus of a conversation that share their items. Headless, on demo
//! data.

use crate::support;
use rune::{MenuItem, Mods, Runtime};
use rusty_slack::ui::{self, State};
use slack_core::{MenuBarState, ViewKind};
use support::windows::{self, handed, in_window, is_open, read};
use support::{click, has_key, info, settle};

const RANDOM: &str = "CDEMORND";
const DM: &str = "DDEMO2";

/// Picks `title` as the menu bar does, in the main window's turn.
fn pick(rt: &mut Runtime<State>, title: &str) {
    let mut state = None;
    rt.update(|s, _| state = Some(s.menu_bar_state()));
    let item: MenuItem<State> = ui::menu_bar_items(&state.unwrap())
        .into_iter()
        .find(|i| i.title() == title)
        .expect(title);
    assert!(item.is_enabled(), "{title} is disabled");
    rt.update(move |s, tx| {
        item.invoke(s, tx);
    });
    handed(rt);
    settle(rt);
}

#[test]
fn the_window_sees_every_shortcut_first() {
    // A key and its menu item never both run, and a text field keeps its own keys.
    let items = ui::menu_bar_items(&MenuBarState::START);
    let keyed: Vec<_> = items
        .iter()
        .filter(|i| i.key_equivalent_shortcut().is_some())
        .collect();
    assert!(keyed.len() > 15);
    assert!(keyed.iter().all(|i| i.is_keys_first()));
}

#[test]
fn a_command_acts_on_the_window_in_front() {
    let mut rt = windows::launch();
    pick(&mut rt, "Threads");
    let kind = rt.state.view_state().view.as_ref().map(|v| v.kind);
    assert_eq!(kind, Some(ViewKind::Threads));

    let key = windows::open(&mut rt, RANDOM);
    let zoom = read(&mut rt, |s| s.zoom_percent());
    pick(&mut rt, "Zoom in");
    in_window(&mut rt, &key, support::settle_frames);
    settle(&mut rt);
    assert!(read(&mut rt, |s| s.zoom_percent()) > zoom);

    pick(&mut rt, "Close window");
    in_window(&mut rt, &key, support::settle_frames);
    handed(&mut rt);
    settle(&mut rt);
    assert!(!is_open(&rt, &key), "the one in front closed");
    assert!(!rt.state.is_window_closed(), "not the main one");
}

#[test]
fn a_closed_window_opens_for_a_command() {
    let mut rt = windows::launch();
    windows::close_main(&mut rt);
    let mut state = None;
    rt.update(|s, _| state = Some(s.menu_bar_state()));
    assert!(!state.unwrap().window_open);
    pick(&mut rt, "Threads");
    assert!(!rt.state.is_window_closed());
}

fn state_of(rt: &mut Runtime<State>) -> MenuBarState {
    let mut state = None;
    rt.update(|s, _| state = Some(s.menu_bar_state()));
    state.unwrap()
}

#[test]
fn a_command_that_shows_something_brings_the_window_forward() {
    // A minimized window stays minimized until it is opened again.
    let mut rt = windows::launch();
    let before = rt.state.raise_count();
    pick(&mut rt, "Zoom in");
    assert_eq!(rt.state.raise_count(), before);
    for title in ["Threads", "Hide sidebar", "Settings…"] {
        let before = rt.state.raise_count();
        pick(&mut rt, title);
        assert!(rt.state.raise_count() > before, "{title}");
    }
}

#[test]
fn a_dialog_of_a_closed_window_does_not_count() {
    let mut rt = windows::launch();
    pick(&mut rt, "Settings…");
    assert!(state_of(&mut rt).modal);
    windows::close_main(&mut rt);
    assert!(!state_of(&mut rt).modal);
    pick(&mut rt, "Threads");
    assert!(!has_key(&rt, "prefs"), "the preferences are gone");
    let kind = rt.state.view_state().view.as_ref().map(|v| v.kind);
    assert_eq!(kind, Some(ViewKind::Threads));
}

#[test]
fn only_a_conversation_on_screen_opens_in_a_window() {
    let mut rt = windows::launch();
    assert!(state_of(&mut rt).conversation);
    pick(&mut rt, "Threads");
    assert!(!state_of(&mut rt).conversation);
}

fn right_click(rt: &mut Runtime<State>, key: &str) {
    let r = info(rt, key).expect("shown").rect;
    let (x, y) = (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    rt.pointer_move(x, y);
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    rt.frame(1.0 / 60.0);
    settle(rt);
}

/// The shared items of the open menu keyed under `menu`, top to bottom, with their names.
fn shared(rt: &Runtime<State>, menu: &str) -> Vec<String> {
    let mut at: Vec<(f32, String)> = ["star", "mute", "copy"]
        .into_iter()
        .filter_map(|k| info(rt, &format!("{menu}-{k}")))
        .map(|e| (e.rect[1], e.label.clone().unwrap_or_default()))
        .collect();
    at.sort_by(|a, b| a.0.total_cmp(&b.0));
    at.into_iter().map(|(_, name)| name).collect()
}

#[test]
fn the_header_and_row_menus_share_their_items() {
    let mut rt = windows::launch();
    for id in [RANDOM, DM] {
        click(&mut rt, id);
        right_click(&mut rt, id);
        let of_row = shared(&rt, "row-menu");
        assert_eq!(of_row.len(), 3, "{of_row:?}");
        assert!(has_key(&rt, "row-menu-view"));
        support::press(&mut rt, rune::Key::Escape, Mods::NONE);
        settle(&mut rt);
        click(&mut rt, "header-kebab");
        assert_eq!(shared(&rt, "header-menu"), of_row);
        support::press(&mut rt, rune::Key::Escape, Mods::NONE);
        settle(&mut rt);
    }
}

#[test]
fn a_row_menu_stays_when_the_conversation_picked_before_it_arrives() {
    let mut rt = windows::launch();
    // A core slower than the two clicks.
    windows::hold_core(&mut rt);
    click(&mut rt, RANDOM);
    right_click(&mut rt, RANDOM);
    assert_eq!(shared(&rt, "row-menu").len(), 3);
    rt.state.core_held = false;
    settle(&mut rt);
    assert_eq!(support::channel(&rt), RANDOM, "the pick arrived");
    assert_eq!(shared(&rt, "row-menu").len(), 3, "the menu is still up");
    // The keys are still the menu's, not the new conversation's box.
    support::press(&mut rt, rune::Key::Escape, Mods::NONE);
    settle(&mut rt);
    assert!(!has_key(&rt, "row-menu-view"));
    assert_eq!(support::focused_key(&rt).as_deref(), Some("composer-input"));
}

#[test]
fn a_row_menu_stays_through_two_picks_and_a_back() {
    let mut rt = windows::launch();
    click(&mut rt, RANDOM);
    settle(&mut rt);
    windows::hold_core(&mut rt);
    click(&mut rt, DM);
    settle(&mut rt);
    // What the first pick's answer shows, taken only after the second pick and the menu.
    let first = rt.state.core_view().expect("a core");
    click(&mut rt, RANDOM);
    right_click(&mut rt, RANDOM);
    let team = first.team_id.clone();
    rt.update(|s, _| s.publish_view_in(&team, first));
    settle(&mut rt);
    assert_eq!(shared(&rt, "row-menu").len(), 3, "after the first pick");
    rt.state.core_held = false;
    rt.state.refresh();
    settle(&mut rt);
    assert_eq!(support::channel(&rt), RANDOM);
    assert_eq!(shared(&rt, "row-menu").len(), 3, "after the second");
    support::press(&mut rt, rune::Key::Escape, Mods::NONE);
    settle(&mut rt);

    windows::hold_core(&mut rt);
    support::press(&mut rt, rune::Key::Command('['), support::primary());
    right_click(&mut rt, RANDOM);
    rt.state.core_held = false;
    settle(&mut rt);
    assert_eq!(support::channel(&rt), DM, "Back arrived");
    assert_eq!(shared(&rt, "row-menu").len(), 3, "after Back");
}

/// Core selects nothing when the open conversation goes and no other is there, which the demo
/// cannot be made to do: the view says so.
#[test]
fn a_switch_to_nothing_that_nobody_asked_for_closes_the_menu() {
    let mut rt = windows::launch();
    click(&mut rt, RANDOM);
    settle(&mut rt);
    right_click(&mut rt, RANDOM);
    assert!(has_key(&rt, "row-menu-view"));
    let mut left = (*rt.state.core_view().expect("a core")).clone();
    left.selected = None;
    let team = left.team_id.clone();
    rt.update(|s, _| s.publish_view_in(&team, left.into()));
    settle(&mut rt);
    assert!(!has_key(&rt, "row-menu-view"), "the menu closed");
}

#[test]
fn an_outlived_menu_leaves_the_focus_to_new_message_and_search() {
    let mut rt = windows::launch();
    windows::hold_core(&mut rt);
    click(&mut rt, RANDOM);
    click(&mut rt, "rail-create");
    rt.state.core_held = false;
    settle(&mut rt);
    click(&mut rt, "create-message");
    settle(&mut rt);
    let focus = support::focused_key(&rt);
    assert_eq!(focus.as_deref(), Some("new-message-to"));

    click(&mut rt, RANDOM);
    settle(&mut rt);
    windows::hold_core(&mut rt);
    click(&mut rt, DM);
    right_click(&mut rt, RANDOM);
    rt.state.core_held = false;
    settle(&mut rt);
    support::press(&mut rt, rune::Key::Command('k'), support::primary());
    settle(&mut rt);
    assert_eq!(support::focused_key(&rt).as_deref(), Some("search-field"));
}

#[test]
fn a_pick_that_moves_no_focus_in_an_outlived_menu_gives_it_to_the_box() {
    let mut rt = windows::launch();
    windows::hold_core(&mut rt);
    click(&mut rt, RANDOM);
    right_click(&mut rt, DM);
    rt.state.core_held = false;
    settle(&mut rt);
    click(&mut rt, "row-menu-mute");
    settle(&mut rt);
    assert!(!has_key(&rt, "row-menu-view"));
    assert_eq!(support::focused_key(&rt).as_deref(), Some("composer-input"));
}

/// The button or the list row that asked for the switch is where the menu returns the focus.
#[test]
fn a_menu_outliving_a_title_bar_switch_gives_the_box_the_focus() {
    let recent = format!("nav-recent-{RANDOM}");
    for by in ["nav-back", recent.as_str()] {
        let mut rt = windows::launch();
        // An entry before the one Back lands on, so the button stays enabled.
        click(&mut rt, "CDEMOGEN");
        settle(&mut rt);
        click(&mut rt, RANDOM);
        settle(&mut rt);
        click(&mut rt, DM);
        settle(&mut rt);
        if by != "nav-back" {
            click(&mut rt, "nav-recent");
            settle(&mut rt);
        }
        windows::hold_core(&mut rt);
        click(&mut rt, by);
        right_click(&mut rt, DM);
        rt.state.core_held = false;
        settle(&mut rt);
        assert_eq!(support::channel(&rt), RANDOM, "{by} arrived");
        assert!(has_key(&rt, "row-menu-view"), "{by}");
        support::press(&mut rt, rune::Key::Escape, Mods::NONE);
        settle(&mut rt);
        let focus = support::focused_key(&rt);
        assert_eq!(focus.as_deref(), Some("composer-input"), "{by}");
    }
}

#[test]
fn more_without_the_rows_items_draws_one_separator() {
    let mut rt = windows::launch();
    click(&mut rt, RANDOM);
    // The room between Leave and what is above it.
    let gap = |rt: &mut Runtime<State>| {
        click(rt, "header-kebab");
        let top = info(rt, "header-menu-leave").expect("leave").rect[1];
        let above = (rt.elements().into_iter())
            .filter(|e| {
                e.key
                    .as_deref()
                    .is_some_and(|k| k.starts_with("header-menu-"))
            })
            .map(|e| e.rect[1] + e.rect[3])
            .filter(|bottom| *bottom <= top)
            .fold(0.0, f32::max);
        support::press(rt, rune::Key::Escape, Mods::NONE);
        settle(rt);
        top - above
    };
    let usual = gap(&mut rt);
    // As a conversation the sidebar lacks and that has no bell.
    rt.state.edit_view(|v| {
        for section in &mut v.sections {
            section.rows.retain(|r| r.id != RANDOM);
        }
        v.bell = None;
    });
    rt.invalidate();
    let bare = gap(&mut rt);
    assert!((bare - usual).abs() < 0.5, "{bare} and {usual}");
}

#[test]
fn view_on_a_row_opens_the_profile_or_the_details() {
    let mut rt = windows::launch();
    right_click(&mut rt, DM);
    click(&mut rt, "row-menu-view");
    settle(&mut rt);
    assert!(has_key(&rt, "profile-pane"));
}

#[test]
fn a_double_click_on_plus_opens_the_file_chooser() {
    let mut rt = windows::launch();
    let (x, y) = rt.find("composer-plus").expect("the plus");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(1.0 / 60.0);
    assert!(has_key(&rt, "upload-menu"), "one click opens it at once");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(&mut rt);
    assert!(!has_key(&rt, "upload-menu"));
    rt.resolve_file_dialog_files(None).expect("a file dialog");
}
