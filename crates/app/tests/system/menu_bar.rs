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
