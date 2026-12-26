//! Preferences that change at once: what Up does in an empty box, the default reminder time and
//! the font. Headless, on demo data.

use crate::support;
use rune::{Key, Mods, Runtime};
use rusty_slack::ui::State;
use slack_core::{Doc, RemindTime, Settings, UiFont, UpArrow};
use std::sync::Arc;
use support::{demo_state, has_text, info, launch, launch_lato, press, primary, scratch, settle};

/// Opens Preferences at `nav`, presses `row` and closes again.
fn pick(rt: &mut Runtime<State>, nav: &str, row: &str) {
    press(rt, Key::Command(','), Mods::CMD);
    settle(rt);
    rt.click(nav);
    settle(rt);
    let key = row.to_string();
    rt.update(move |_, tx| tx.scroll_into_view(key));
    settle(rt);
    rt.click(row);
    settle(rt);
}

fn close(rt: &mut Runtime<State>) {
    press(rt, Key::Escape, Mods::NONE);
    settle(rt);
}

/// The demo's newest message made yours, so Up has one to edit.
fn with_own_message() -> (Runtime<State>, String) {
    let mut state = demo_state();
    let mut own = String::new();
    state.edit_view(|v| {
        let n = v.messages.len();
        let m = Arc::make_mut(&mut v.messages[n - 1]);
        m.is_own = true;
        m.edit_text = Some("mine".into());
        m.edit_doc = Some(Doc::from_mrkdwn("mine"));
        own = m.ts.clone();
        v.last_own_ts = Some(own.clone());
    });
    (launch(state, true), own)
}

#[test]
fn up_does_what_was_chosen_at_once() {
    let (_tmp, dir) = scratch();
    let (mut rt, own) = with_own_message();
    rt.state.set_settings_dir(dir.clone());
    pick(&mut rt, "prefs-nav-messages", "prefs-up-list");
    close(&mut rt);
    assert_eq!(Settings::load(&dir).up_arrow, UpArrow::MessageList);

    press(&mut rt, Key::Up, Mods::NONE);
    settle(&mut rt);
    assert_eq!(rt.state.editing(), None);
    assert_eq!(rt.state.focused_message(), Some(own.as_str()));
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);
    press(&mut rt, Key::Up, primary());
    settle(&mut rt);
    assert_eq!(rt.state.editing(), Some(own.as_str()), "Cmd+Up stays");
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);

    pick(&mut rt, "prefs-nav-messages", "prefs-up-edit");
    close(&mut rt);
    press(&mut rt, Key::Up, Mods::NONE);
    settle(&mut rt);
    assert_eq!(rt.state.editing(), Some(own.as_str()));
}

#[test]
fn the_reminder_time_is_in_the_next_remind_menu() {
    let (_tmp, dir) = scratch();
    let (mut rt, _) = with_own_message();
    rt.state.set_settings_dir(dir.clone());
    pick(&mut rt, "prefs-nav-notifications", "here-remind");
    rt.update(|_, tx| tx.scroll_into_view("here-remind-14-30"));
    settle(&mut rt);
    rt.click("here-remind-14-30");
    settle(&mut rt);
    close(&mut rt);
    let at = RemindTime::new(14, 30).unwrap();
    assert_eq!(Settings::load(&dir).reminder_time, at);

    press(&mut rt, Key::Up, Mods::SHIFT);
    settle(&mut rt);
    press(&mut rt, Key::Text("m".into()), Mods::NONE);
    settle(&mut rt);
    let set = at.label(Settings::default().clock);
    assert!(has_text(&rt, &format!("Tomorrow at {set}")));
    assert!(has_text(&rt, &format!("Next week (Monday at {set})")));
}

#[test]
fn the_font_changes_at_once_and_is_saved() {
    let (_tmp, dir) = scratch();
    let mut rt = launch_lato(demo_state(), true);
    rt.state.set_settings_dir(dir.clone());
    press(&mut rt, Key::Command(','), Mods::CMD);
    settle(&mut rt);
    // As wide as its word.
    let width = |rt: &Runtime<State>| info(rt, "prefs-zoom-reset").expect("reset").rect[2];
    let lato = width(&rt);
    rt.click("prefs-font-system");
    settle(&mut rt);
    assert_eq!(Settings::load(&dir).font, UiFont::System);
    // Which fonts other systems have installed is the runner's own.
    if cfg!(target_os = "macos") {
        assert_ne!(width(&rt), lato, "measured in the system's font");
    }
    rt.click("prefs-font-app");
    settle(&mut rt);
    assert_eq!(Settings::load(&dir).font, UiFont::App);
    assert_eq!(width(&rt), lato);
}
