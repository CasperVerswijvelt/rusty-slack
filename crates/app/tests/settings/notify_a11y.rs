//! The notification settings by keyboard and screen reader: the Preferences pane and the
//! header's bell.

use crate::support;

use rune::a11y::Role;
use rune::{Key, Mods, Runtime};
use rusty_slack::sound::RecordingPlayer;
use rusty_slack::ui::State;
use slack_core::Level;
use std::sync::Arc;
use support::{
    demo_runtime_keys, demo_state, focused_key, info, launch, press, reader, settle, wait,
    wait_synced,
};

fn pane() -> Runtime<State> {
    let mut state = demo_state();
    state.set_sound_player(Arc::new(RecordingPlayer::default()));
    let mut rt = launch(state, true);
    wait_synced(&mut rt);
    press(&mut rt, Key::Command(','), Mods::CMD);
    settle(&mut rt);
    rt.click("prefs-nav-notifications");
    settle(&mut rt);
    rt
}

fn tab_to(rt: &mut Runtime<State>, key: &str) {
    for _ in 0..200 {
        if focused_key(rt).as_deref() == Some(key) {
            return;
        }
        press(rt, Key::Tab, Mods::NONE);
    }
    panic!("Tab never reached {key}");
}

fn name(rt: &Runtime<State>, key: &str) -> String {
    info(rt, key).and_then(|e| e.label).expect(key)
}

fn level(rt: &Runtime<State>) -> Level {
    rt.state.view_state().notify_pane.global
}

#[test]
fn the_levels_are_one_named_group_whose_arrows_only_move() {
    let mut rt = pane();
    let tree = rt.accessibility_tree().nodes;
    assert!(tree.iter().any(|(_, n)| {
        n.role() == Role::RadioGroup && n.label() == Some("What to notify you about")
    }));
    let start = level(&rt);
    let keys = [
        "notif-level-everything",
        "notif-level-mentions",
        "notif-level-nothing",
    ];
    let at = [Level::Everything, Level::Mentions, Level::Nothing]
        .iter()
        .position(|l| *l == start)
        .unwrap();
    tab_to(&mut rt, keys[at]);
    let (arrow, to) = if at == 0 {
        (Key::Down, 1)
    } else {
        (Key::Up, at - 1)
    };
    press(&mut rt, arrow, Mods::NONE);
    assert_eq!(focused_key(&rt).as_deref(), Some(keys[to]));
    assert_eq!(level(&rt), start, "an arrow chose");
    press(&mut rt, Key::Text(" ".into()), Mods::NONE);
    wait(&mut rt, "the level", |s| {
        s.view_state().notify_pane.global != start
    });
}

#[test]
fn a_select_says_its_value_and_what_it_sets_and_its_menu_reads_by_arrows() {
    let mut rt = pane();
    let days = rt
        .state
        .view_state()
        .notify_pane
        .schedule_view
        .days_label
        .clone();
    assert_eq!(
        name(&rt, "notif-days"),
        format!("{days}, Allow notifications")
    );
    let sound = name(&rt, "here-sound-direct");
    assert!(sound.ends_with(", Direct messages"), "{sound:?}");

    tab_to(&mut rt, "notif-days");
    press(&mut rt, Key::Enter, Mods::NONE);
    settle(&mut rt);
    press(&mut rt, Key::Down, Mods::NONE);
    let on = reader(&rt);
    assert_eq!(on.role(), Role::MenuItemCheckBox, "{:?}", on.label());
    assert!(on.toggled().is_some(), "no state");
}

#[test]
fn a_schedule_time_menu_opens_at_its_ticked_time() {
    let mut rt = pane();
    // Below the exceptions.
    rt.update(|_, tx| tx.scroll_into_view("notif-days"));
    settle(&mut rt);
    rt.click("notif-days");
    settle(&mut rt);
    rt.click("notif-days-every");
    wait(&mut rt, "the hours", |s| {
        s.view_state().notify_pane.schedule_view.hours.is_some()
    });
    let pane = &rt.state.view_state().notify_pane;
    let hours = pane.schedule_view.hours.as_ref().unwrap();
    let ticked = |key: &str, sel: &slack_core::TimeSelect| {
        let (h, m) = sel
            .options
            .iter()
            .find(|c| c.checked)
            .expect("a tick")
            .value;
        (key.to_string(), format!("{key}-{h}-{m}"))
    };
    let menus = [
        ticked("notif-from", &hours.from),
        ticked("notif-to", &hours.to),
    ];
    for (field, row) in menus {
        rt.update(|_, tx| tx.scroll_into_view(field.clone()));
        settle(&mut rt);
        rt.click(&field);
        settle(&mut rt);
        let e = info(&rt, &row).unwrap_or_else(|| panic!("{row}"));
        assert!(
            e.rect[3] > 0.0 && e.rect[3] - e.visible[3] < 1.0,
            "{row}: {e:?}"
        );
        press(&mut rt, Key::Escape, Mods::NONE);
        settle(&mut rt);
    }
}

#[test]
fn the_bell_says_its_level_and_its_menu_reads_by_arrows() {
    let mut rt = demo_runtime_keys();
    wait_synced(&mut rt);
    wait(&mut rt, "the bell", |s| s.view_state().bell.is_some());
    let choice = rt.state.view_state().bell.as_ref().unwrap().choice();
    let said = name(&rt, "header-bell");
    assert!(
        said.starts_with(&format!("Notifications, {}", choice.label())),
        "{said:?}"
    );
    tab_to(&mut rt, "header-bell");
    press(&mut rt, Key::Enter, Mods::NONE);
    settle(&mut rt);
    let tree = rt.accessibility_tree().nodes;
    assert!(
        tree.iter()
            .any(|(_, n)| n.role() == Role::Menu && n.label() == Some("Notifications")),
        "the menu has no name"
    );
    press(&mut rt, Key::Down, Mods::NONE);
    let on = reader(&rt);
    assert_eq!(on.role(), Role::MenuItemCheckBox, "{:?}", on.label());
    assert!(on.toggled().is_some(), "no state");
}
