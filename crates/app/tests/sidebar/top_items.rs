//! Hiding the sidebar's top items: their menu, the rail's More menu and the Preferences switches.
//! Headless, on the demo workspace.

use crate::support;
use rune::{Key, Mods, Runtime};
use rusty_slack::ui::State;
use slack_core::ViewKind;
use support::folds::{FRAME, answered, biggest, rect};
use support::{
    arrow_to, demo_runtime_keys, focused_key, has_key, info, press, settle, step, wait, wait_synced,
};

fn ready() -> Runtime<State> {
    let mut rt = demo_runtime_keys();
    wait_synced(&mut rt);
    rt
}

fn hidden(rt: &Runtime<State>) -> usize {
    rt.state.view_state().hidden_top_items.len()
}

fn open_prefs(rt: &mut Runtime<State>) {
    press(rt, Key::Command(','), Mods::CMD);
    settle(rt);
    rt.click("prefs-nav-sidebar");
    settle(rt);
}

fn close(rt: &mut Runtime<State>) {
    press(rt, Key::Escape, Mods::NONE);
    settle(rt);
}

fn hide_by_menu(rt: &mut Runtime<State>, key: &str) {
    arrow_to(rt, "/sidebar-rows/", key);
    press(rt, Key::ContextMenu, Mods::NONE);
    settle(rt);
    let before = hidden(rt);
    rt.click("top-menu-hide");
    wait(rt, "the item to go", |s| {
        s.view_state().hidden_top_items.len() > before
    });
}

#[test]
fn a_hidden_item_moves_to_more_and_keeps_its_shortcut_and_open_view() {
    let mut rt = ready();
    rt.click("top-threads");
    wait(&mut rt, "threads", |s| {
        let view = s.view_state().view.as_ref();
        view.is_some_and(|v| v.kind == ViewKind::Threads)
    });
    hide_by_menu(&mut rt, "top-threads");
    assert!(!has_key(&rt, "top-threads"));
    assert!(has_key(&rt, "top-unreads"), "only the one");
    let kind = |rt: &Runtime<State>| rt.state.view_state().view.as_ref().map(|v| v.kind);
    assert_eq!(kind(&rt), Some(ViewKind::Threads), "the view stays open");

    rt.click("rail-tile-More");
    settle(&mut rt);
    assert!(has_key(&rt, "more-threads"));
    assert!(!has_key(&rt, "more-people"), "not hidden");
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);

    rt.click("top-unreads");
    settle(&mut rt);
    let chord = Mods {
        shift: true,
        ..support::primary()
    };
    press(&mut rt, Key::Command('t'), chord);
    wait(&mut rt, "threads again", |s| {
        let view = s.view_state().view.as_ref();
        view.is_some_and(|v| v.kind == ViewKind::Threads)
    });
}

#[test]
fn all_hidden_leaves_no_gap_and_preferences_bring_one_back() {
    let mut rt = ready();
    let first = |rt: &Runtime<State>| {
        let id = rt.state.view_state().sections[0].id.clone();
        info(rt, &format!("section-header-{id}"))
            .expect("header")
            .rect[1]
    };
    let top = info(&rt, "top-unreads").expect("first item").rect[1];
    open_prefs(&mut rt);
    for slot in ["unreads", "threads", "later", "drafts", "people"] {
        rt.click(&format!("prefs-top-{slot}"));
        settle(&mut rt);
    }
    close(&mut rt);
    wait(&mut rt, "all gone", |s| s.view_state().top_items.is_empty());
    assert!(!has_key(&rt, "sidebar-rule"));
    assert!(first(&rt) < top + 40.0, "{} {top}", first(&rt));

    rt.click("rail-tile-More");
    settle(&mut rt);
    for key in [
        "more-unreads",
        "more-threads",
        "more-top-later",
        "more-drafts",
        "more-people",
    ] {
        assert!(has_key(&rt, key), "{key}");
    }
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);

    open_prefs(&mut rt);
    rt.click("prefs-top-later");
    wait(&mut rt, "Later back", |s| {
        s.view_state().top_items.len() == 1
    });
    assert!(has_key(&rt, "top-later"));
}

#[test]
fn the_menu_opens_the_sidebar_preferences() {
    let mut rt = ready();
    arrow_to(&mut rt, "/sidebar-rows/", "top-people");
    press(&mut rt, Key::Function(10), Mods::SHIFT);
    settle(&mut rt);
    rt.click("top-menu-prefs");
    settle(&mut rt);
    assert!(has_key(&rt, "prefs-top-people"));
}

/// Hides the item at `key` with the keyboard alone.
fn hide_by_keys(rt: &mut Runtime<State>, key: &str) {
    arrow_to(rt, "/sidebar-rows/", key);
    press(rt, Key::ContextMenu, Mods::NONE);
    settle(rt);
    press(rt, Key::Down, Mods::NONE);
    press(rt, Key::Enter, Mods::NONE);
}

#[test]
fn hiding_and_showing_a_top_item_eases() {
    let mut rt = ready();
    let next = "top-later";
    let from = rect(&rt, next)[1];
    hide_by_keys(&mut rt, "top-threads");
    let ease = |rt: &mut Runtime<State>, was: f32| {
        let f: Vec<f32> = (0..40)
            .map(|_| {
                step(rt, FRAME);
                rect(rt, next)[1]
            })
            .collect();
        let end = f[f.len() - 1];
        assert!((was - end).abs() > 20.0, "{was} {f:?}");
        let most = (was - end).abs() * 0.6;
        assert!(biggest(was, &f) < most, "a jump: {was} {f:?}");
    };
    answered(&mut rt, "hidden", |s| {
        !s.view_state().hidden_top_items.is_empty()
    });
    ease(&mut rt, from);
    settle(&mut rt);
    assert!(!has_key(&rt, "top-threads"));

    let from = rect(&rt, next)[1];
    open_prefs(&mut rt);
    rt.click("prefs-top-threads");
    answered(&mut rt, "shown", |s| {
        s.view_state().hidden_top_items.is_empty()
    });
    ease(&mut rt, from);
}

#[test]
fn hiding_from_the_keyboard_moves_the_focus_on() {
    let mut rt = ready();
    for (gone, to) in [("top-threads", "top-later"), ("top-people", "top-drafts")] {
        hide_by_keys(&mut rt, gone);
        wait(&mut rt, gone, |s| {
            let view = s.view_state();
            let shown = view.top_items.iter().map(|i| i.title.as_str());
            !shown.into_iter().any(|t| gone.ends_with(&t.to_lowercase()))
        });
        settle(&mut rt);
        let focused = focused_key(&rt);
        assert!(
            focused.as_deref().is_some_and(|f| f.ends_with(to)),
            "{gone}: {focused:?}"
        );
    }
}
