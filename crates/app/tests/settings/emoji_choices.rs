//! The emoji choices of Preferences > Messages reach the hover toolbar. Headless, demo data.

use crate::support;
use rune::{Key, Mods, Runtime};
use rusty_slack::ui::State;
use support::{demo_state, has_key, hover, launch, press, settle, type_text, wait};

fn quick(rt: &Runtime<State>) -> Vec<String> {
    let set = &rt.state.view_state().quick_reactions;
    set.iter()
        .map(|e| e.name.split("::").next().unwrap().to_string())
        .collect()
}

fn open_messages_pane(rt: &mut Runtime<State>) {
    press(rt, Key::Command(','), Mods::CMD);
    settle(rt);
    rt.click("prefs-nav-messages");
    settle(rt);
}

/// The keys of the one-click buttons on the newest message's toolbar.
fn toolbar(rt: &mut Runtime<State>) -> Vec<String> {
    let ts = rt.state.view_state().messages.last().unwrap().ts.clone();
    hover(rt, &format!("line-{ts}"));
    settle(rt);
    assert!(has_key(rt, &format!("react-{ts}")), "the toolbar shows");
    let prefix = format!("quick-{ts}-");
    let keys = rt.elements().into_iter().filter(|e| !e.exiting);
    keys.filter_map(|e| Some(e.key?.strip_prefix(&prefix)?.to_string()))
        .collect()
}

#[test]
fn a_choice_in_the_pane_changes_the_toolbar() {
    let mut rt = launch(demo_state(), true);
    // Tall enough that the whole pane shows.
    rt.set_viewport((1200.0, 1600.0), 1.0);
    settle(&mut rt);
    wait(&mut rt, "the messages", |s| {
        !s.view_state().messages.is_empty()
    });
    let used = quick(&rt);
    assert_eq!(toolbar(&mut rt), used);

    open_messages_pane(&mut rt);
    rt.click("prefs-one-click-own");
    wait(&mut rt, "your own set", |_| true);
    assert_eq!(quick(&rt), used, "it starts as what showed");
    // The picker a slot opens lies over Preferences and takes the pick.
    rt.update(|_, tx| tx.scroll_into_view("prefs-one-click-0".to_string()));
    settle(&mut rt);
    rt.click("prefs-one-click-0");
    settle(&mut rt);
    type_text(&mut rt, "rocket");
    settle(&mut rt);
    press(&mut rt, Key::Enter, Mods::NONE);
    wait(&mut rt, "the pick", |s| {
        s.view_state().quick_reactions[0].name == "rocket"
    });
    assert!(has_key(&rt, "prefs"), "Preferences stays open");
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);
    assert_eq!(
        toolbar(&mut rt),
        ["rocket", used[1].as_str(), used[2].as_str()]
    );

    open_messages_pane(&mut rt);
    rt.click("prefs-one-click");
    wait(&mut rt, "no buttons", |s| {
        s.view_state().quick_reactions.is_empty()
    });
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);
    assert_eq!(toolbar(&mut rt), Vec::<String>::new());
}
