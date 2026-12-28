//! Home's list where the window has no room to dock it: shown over the messages.

use crate::support;
use rune::{Env, Key, Mods, Runtime};
use rusty_slack::ui::{self, State};
use slack_core::{ActivityFilter, ViewKind};
use support::{demo_state, focused_key, has_key, press, settle};

const NARROW: (f32, f32) = (600.0, 500.0);
const BUTTON: &str = "list-show";
const PANEL: &str = "list-over";

fn focused_path(rt: &Runtime<State>) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|e| e.focused && !e.exiting)
        .map(|e| e.path)
}

fn narrow() -> Runtime<State> {
    let mut rt = Runtime::new(demo_state(), ui::view, NARROW, Env::new(true, 1.0));
    rt.on_key = Some(ui::on_key);
    rt.poll = Some(ui::poll);
    rt.frame(0.0);
    rt.frame(1.0 / 60.0);
    settle(&mut rt);
    rt
}

fn shortcut(rt: &mut Runtime<State>) {
    let mods = Mods {
        shift: true,
        ..support::primary()
    };
    press(rt, Key::Command('d'), mods);
    settle(rt);
}

fn open(rt: &Runtime<State>) -> bool {
    let all = rt.elements();
    all.iter()
        .any(|e| !e.exiting && e.key.as_deref() == Some(PANEL))
}

fn selected(rt: &Runtime<State>) -> String {
    support::channel(rt)
}

#[test]
fn the_shortcut_and_the_button_show_the_list_with_the_focus_on_the_open_row() {
    let mut rt = narrow();
    assert!(has_key(&rt, BUTTON) && !open(&rt));
    let before = focused_key(&rt);
    shortcut(&mut rt);
    assert!(open(&rt));
    assert_eq!(focused_key(&rt), Some(selected(&rt)));
    shortcut(&mut rt);
    assert!(!open(&rt));
    assert_eq!(focused_key(&rt), before);

    rt.click(BUTTON);
    settle(&mut rt);
    assert!(open(&rt));
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);
    assert!(!open(&rt));
    // Back to where it was: the button the click focused.
    assert_eq!(focused_key(&rt).as_deref(), Some(BUTTON));
}

#[test]
fn a_press_outside_and_choosing_a_conversation_close_it() {
    let mut rt = narrow();
    shortcut(&mut rt);
    support::click_title_bar(&mut rt);
    settle(&mut rt);
    assert!(!open(&rt));

    for again in [false, true] {
        shortcut(&mut rt);
        let row = if again {
            selected(&rt)
        } else {
            "CDEMODSN".into()
        };
        rt.click(&row);
        support::wait(&mut rt, "#design", |s| {
            s.view_state().selected.as_deref() == Some("CDEMODSN")
        });
        settle(&mut rt);
        assert!(!open(&rt), "again: {again}");
    }
}

#[test]
fn tab_stays_in_it_and_a_rows_menu_keeps_it() {
    let mut rt = narrow();
    shortcut(&mut rt);
    for _ in 0..8 {
        press(&mut rt, Key::Tab, Mods::NONE);
        let at = focused_path(&rt).expect("a focused control");
        assert!(at.contains("list-over"), "Tab left the list: {at}");
    }
    let row = support::info(&rt, &selected(&rt)).expect("the row").rect;
    let (x, y) = (row[0] + 20.0, row[1] + row[3] / 2.0);
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    settle(&mut rt);
    assert!(has_key(&rt, "row-menu-star") && open(&rt));
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);
    assert!(!has_key(&rt, "row-menu-star") && open(&rt));

    rt.update(|_, tx| tx.scroll_into_view("add-channels".to_string()));
    settle(&mut rt);
    rt.click("add-channels");
    settle(&mut rt);
    assert!(open(&rt));
}

#[test]
fn a_window_grown_wide_enough_docks_the_list() {
    let mut rt = narrow();
    shortcut(&mut rt);
    rt.set_viewport((1200.0, 800.0), 1.0);
    settle(&mut rt);
    assert!(!open(&rt), "the list over the messages stayed");
    assert!(!has_key(&rt, BUTTON), "{:?}", support::info(&rt, BUTTON));
    let row = selected(&rt);
    let found: Vec<_> = (rt.elements().into_iter())
        .filter(|e| e.key.as_deref() == Some(row.as_str()))
        .map(|e| (e.path, e.rect, e.visible, e.exiting))
        .collect();
    assert!(found.iter().any(|f| !f.3 && f.2[2] > 0.0), "{found:#?}");
    shortcut(&mut rt);
    assert!(!open(&rt), "a wide window toggles the docked list");
}

#[test]
fn f6_lands_on_no_hidden_list() {
    let mut rt = narrow();
    for _ in 0..6 {
        press(&mut rt, Key::Function(6), Mods::NONE);
        let at = focused_path(&rt).unwrap_or_default();
        assert!(
            !at.contains("/sidebar-"),
            "F6 landed on the hidden list: {at}"
        );
    }
}

fn command(rt: &mut Runtime<State>, c: char, shift: bool) {
    let mods = Mods {
        shift,
        ..support::primary()
    };
    press(rt, Key::Command(c), mods);
    settle(rt);
}

#[test]
fn cmd_k_closes_the_list_and_opens_search() {
    let mut rt = narrow();
    shortcut(&mut rt);
    command(&mut rt, 'k', false);
    assert!(!open(&rt));
    assert_eq!(focused_key(&rt).as_deref(), Some("search-field"));
}

#[test]
fn a_shortcut_that_leaves_the_list_closes_it() {
    let primary = support::primary();
    let shifted = Mods {
        shift: true,
        ..primary
    };
    for (name, key, mods) in [
        ("find here", Key::Command('f'), primary),
        ("new message", Key::Command('n'), primary),
        ("threads", Key::Command('t'), shifted),
        ("next conversation", Key::Down, Mods::ALT),
        ("previous conversation", Key::Up, Mods::ALT),
        ("jump to new", Key::Command('j'), primary),
    ] {
        let mut rt = narrow();
        shortcut(&mut rt);
        press(&mut rt, key, mods);
        settle(&mut rt);
        assert!(!open(&rt), "{name}");
    }
    // F6 stays in the list, or closes it.
    let mut rt = narrow();
    shortcut(&mut rt);
    press(&mut rt, Key::Function(6), Mods::NONE);
    settle(&mut rt);
    let at = focused_path(&rt).unwrap_or_default();
    assert!(!open(&rt) || at.contains(PANEL), "F6: {at}");
}

#[test]
fn compose_with_the_new_message_already_open_closes_it() {
    let mut rt = narrow();
    command(&mut rt, 'n', false);
    shortcut(&mut rt);
    assert!(open(&rt));
    rt.click("sidebar-compose");
    settle(&mut rt);
    assert!(!open(&rt));
    assert_eq!(focused_key(&rt).as_deref(), Some("new-message-to"));
}

#[test]
fn the_dms_list_opens_on_its_row_and_find_a_dm_closes_it() {
    let mut rt = narrow();
    // Narrow enough to hide a side list too.
    rt.set_viewport((540.0, 500.0), 1.0);
    command(&mut rt, 'k', true);
    settle(&mut rt);
    shortcut(&mut rt);
    rt.click("dm-find");
    support::type_text(&mut rt, "a");
    let before = selected(&rt);
    press(&mut rt, Key::Enter, Mods::NONE);
    support::wait(&mut rt, "the first DM", |s| {
        s.view_state().selected.as_deref() != Some(before.as_str())
    });
    settle(&mut rt);
    assert!(!open(&rt));

    // The row of the open DM takes the focus.
    shortcut(&mut rt);
    let row = format!("dm-row-{}", selected(&rt));
    assert_eq!(focused_key(&rt), Some(row));
    // Enter on the match that is open already still closes.
    rt.click("dm-find");
    press(&mut rt, Key::Enter, Mods::NONE);
    settle(&mut rt);
    assert!(!open(&rt));
}

#[test]
fn another_tab_of_the_list_keeps_it() {
    let mut rt = narrow();
    rt.set_viewport((540.0, 500.0), 1.0);
    command(&mut rt, 'm', true);
    shortcut(&mut rt);
    rt.click("activity-tab-mentions");
    let mentions = ViewKind::Activity(ActivityFilter::Mentions);
    support::wait(&mut rt, "mentions", move |s| {
        s.view_state().side.as_ref().map(|d| d.kind) == Some(mentions)
    });
    settle(&mut rt);
    assert!(open(&rt));
    let tab = support::info(&rt, "activity-tab-mentions").expect("the tab");
    assert!(tab.path.contains(PANEL), "{}", tab.path);
}
