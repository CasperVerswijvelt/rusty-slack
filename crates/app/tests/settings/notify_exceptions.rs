//! Preferences > Notifications, "Exceptions to the defaults", by keyboard on the demo's five.

use crate::support;

use rune::{Key, Mods, Runtime};
use rusty_slack::ui::State;
use slack_core::{BellChoice, ExceptionRow};
use support::{demo_runtime_keys, focused_key, has_text, info, press, settle, wait, wait_synced};

fn pane() -> Runtime<State> {
    let mut rt = demo_runtime_keys();
    wait_synced(&mut rt);
    press(&mut rt, Key::Command(','), Mods::CMD);
    settle(&mut rt);
    rt.click("prefs-nav-notifications");
    wait(&mut rt, "the exceptions", |s| rows(s).len() == 5);
    settle(&mut rt);
    rt
}

fn rows(s: &State) -> &[ExceptionRow] {
    &s.view_state().notify_pane.exceptions
}

fn ids(rt: &Runtime<State>) -> Vec<&str> {
    rows(&rt.state).iter().map(|r| r.id.as_str()).collect()
}

fn choice(rt: &Runtime<State>, id: &str) -> Option<BellChoice> {
    let row = rows(&rt.state).iter().find(|r| r.id == id);
    row.map(|r| r.bell.choice())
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

/// Presses the focused control and waits for `done`.
fn space(rt: &mut Runtime<State>, what: &str, done: impl Fn(&State) -> bool) {
    press(rt, Key::Text(" ".into()), Mods::NONE);
    wait(rt, what, done);
    settle(rt);
}

fn listed(s: &State, id: &str) -> bool {
    rows(s).iter().any(|r| r.id == id)
}

const ALL: [&str; 5] = ["CDEMOANN", "CDEMOGEN", "CDEMORND", "GDEMO1", "DDEMO2"];

#[test]
fn a_toggle_changes_the_level_and_the_default_takes_the_row_away() {
    let mut rt = pane();
    assert_eq!(ids(&rt), ALL);
    assert_eq!(choice(&rt, "GDEMO1"), Some(BellChoice::JustMentions));
    let label = |rt: &Runtime<State>, k: &str| info(rt, k).and_then(|e| e.label).expect(k);
    assert_eq!(
        label(&rt, "exc-mentions-CDEMOGEN"),
        "Just mentions, general"
    );

    tab_to(&mut rt, "exc-mute-DDEMO2");
    space(&mut rt, "muted", |s| {
        rows(s)
            .iter()
            .any(|r| r.id == "DDEMO2" && r.bell.choice() == BellChoice::MuteAndHide)
    });
    assert_eq!(focused_key(&rt).as_deref(), Some("exc-mute-DDEMO2"));

    // The default for channels: the row goes and the next one's same control takes the keys.
    let mut rt = pane();
    tab_to(&mut rt, "exc-mentions-CDEMOGEN");
    space(&mut rt, "general gone", |s| !listed(s, "CDEMOGEN"));
    assert_eq!(focused_key(&rt).as_deref(), Some("exc-mentions-CDEMORND"));
}

#[test]
fn reset_hands_the_keys_on_and_the_last_row_leaves_one_line() {
    let mut rt = pane();
    tab_to(&mut rt, "exc-reset-CDEMORND");
    space(&mut rt, "random gone", |s| !listed(s, "CDEMORND"));
    assert_eq!(focused_key(&rt).as_deref(), Some("exc-reset-GDEMO1"));
    let muted = |s: &State| {
        let mut rows = s.view_state().sections.iter().flat_map(|s| &s.rows);
        rows.any(|r| r.id == "CDEMORND" && r.muted)
    };
    wait(&mut rt, "unmuted in the sidebar", |s| !muted(s));

    // The last row: the previous one's.
    tab_to(&mut rt, "exc-reset-DDEMO2");
    space(&mut rt, "grace gone", |s| !listed(s, "DDEMO2"));
    assert_eq!(focused_key(&rt).as_deref(), Some("exc-reset-GDEMO1"));

    space(&mut rt, "group gone", |s| !listed(s, "GDEMO1"));
    tab_to(&mut rt, "exc-reset-CDEMOGEN");
    space(&mut rt, "general gone", |s| !listed(s, "CDEMOGEN"));
    assert_eq!(focused_key(&rt).as_deref(), Some("exc-reset-CDEMOANN"));
    space(&mut rt, "empty", |s| rows(s).is_empty());
    assert_eq!(focused_key(&rt).as_deref(), Some("notif-level-mentions"));
    assert!(has_text(
        &rt,
        "No exceptions. Every conversation follows the defaults."
    ));
}

#[test]
fn under_a_default_of_nothing_reset_is_off_where_it_cannot_reach_it() {
    let mut rt = pane();
    rt.update(|_, tx| tx.scroll_into_view("notif-level-nothing".to_string()));
    settle(&mut rt);
    rt.click("notif-level-nothing");
    wait(&mut rt, "nothing", |s| {
        s.view_state().notify_pane.global == slack_core::Level::Nothing
    });
    settle(&mut rt);
    let off = |rt: &Runtime<State>, k: &str| info(rt, k).expect(k).disabled;
    // A level of its own, and only muted.
    assert!(off(&rt, "exc-reset-DDEMO2"));
    assert!(!off(&rt, "exc-reset-CDEMORND"));
}
