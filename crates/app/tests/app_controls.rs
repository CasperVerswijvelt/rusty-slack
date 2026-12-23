//! Using a control of an app's message, headless on the demo: open a menu, pick, confirm or
//! close, one command goes out.

mod support;

use rune::{Env, Key, Mods, Runtime};
use rusty_slack::ui::{self, State};
use slack_core::interact::control::{Confirm, Kind};
use slack_core::interact::menu::{MenuState, OpenMenu};
use slack_core::interact::{Choice, OptionKey};
use slack_core::{BlockRow, Command, ControlRow, MessageRow};
use std::sync::Arc;
use support::{demo_state, has_key, press, settle, type_text, wait};

/// The select of the demo alert: its message, its key and the control.
fn select(m: &MessageRow) -> Option<(String, ControlRow)> {
    m.blocks.iter().enumerate().find_map(|(i, b)| {
        let BlockRow::Actions(list) = b else {
            return None;
        };
        let (j, c) = list
            .iter()
            .enumerate()
            .find(|(_, c)| matches!(c.control.kind, Kind::Menu { .. }))?;
        Some((format!("block-m-{}-{i}-control-{j}", m.ts), c.clone()))
    })
}

/// #links with a confirm put on the alert's select.
fn alert_with_confirm() -> (Runtime<State>, String, ControlRow) {
    // Tall enough for all of #links, so the alert is on screen.
    let env = Env::new(true, 1.0);
    let mut rt = Runtime::new(demo_state(), ui::view, (1200.0, 2600.0), env);
    rt.on_key = Some(ui::on_key);
    rt.frame(0.0);
    rt.frame(1.0 / 60.0);
    rt.click("CDEMOLNK");
    wait(&mut rt, "#links", |s| {
        s.view_state().messages.iter().any(|m| select(m).is_some())
    });
    let mut v = rt.state.view_state().clone();
    let mut found = None;
    for m in &mut v.messages {
        for b in &mut Arc::make_mut(m).blocks {
            let BlockRow::Actions(list) = b else { continue };
            for c in list {
                if matches!(c.control.kind, Kind::Menu { .. }) {
                    c.control.confirm = Some(Confirm {
                        title: Some("Assign?".into()),
                        text: Vec::new(),
                        confirm: "Assign".into(),
                        deny: "Keep".into(),
                        danger: false,
                    });
                }
            }
        }
        found = found.or_else(|| select(m));
    }
    let (key, c) = found.expect("the alert's select");
    rt.state.publish_view(Arc::new(v));
    rt.invalidate();
    settle(&mut rt);
    (rt, key, c)
}

fn uses(rt: &Runtime<State>) -> Vec<Command> {
    let sent = rt.state.sent_commands().iter();
    let uses = |c: &&Command| {
        matches!(
            c,
            Command::UseControl { .. } | Command::CloseControlMenu { send: true, .. }
        )
    };
    sent.filter(uses).cloned().collect()
}

#[test]
fn a_picked_option_is_sent_once_after_its_confirm_and_not_on_cancel() {
    let (mut rt, key, c) = alert_with_confirm();
    let second = format!("{key}-option-1");

    // Cancel: nothing goes out.
    rt.click(&key);
    settle(&mut rt);
    rt.click(&second);
    settle(&mut rt);
    assert!(uses(&rt).is_empty(), "sent before the confirm");
    rt.click("app-use-confirm-cancel");
    settle(&mut rt);
    assert!(!has_key(&rt, "app-use-confirm"));
    assert!(uses(&rt).is_empty());

    // By keys: open, move to the second option, pick, confirm.
    rt.update(|_, tx| tx.focus(key.clone(), true));
    press(&mut rt, Key::Enter, Mods::NONE);
    settle(&mut rt);
    press(&mut rt, Key::Down, Mods::NONE);
    press(&mut rt, Key::Enter, Mods::NONE);
    settle(&mut rt);
    press(&mut rt, Key::Enter, Mods::NONE);
    settle(&mut rt);
    let sent = uses(&rt);
    let [Command::UseControl { id, stamp, choice }] = sent.as_slice() else {
        panic!("one use: {sent:?}");
    };
    assert_eq!(Some(id), c.control.id.as_ref());
    assert_eq!(Some(*stamp), c.control.stamp);
    assert_eq!(*choice, Choice::Options(vec![OptionKey::Own(1)]));
}

/// The control of #app-controls whose label is `label`: its key and itself.
fn labelled(m: &MessageRow, label: &str) -> Option<(String, ControlRow)> {
    m.blocks.iter().enumerate().find_map(|(i, b)| {
        let BlockRow::Actions(list) = b else {
            return None;
        };
        let (j, c) = list
            .iter()
            .enumerate()
            .find(|(_, c)| c.control.label == label)?;
        Some((format!("block-m-{}-{i}-control-{j}", m.ts), c.clone()))
    })
}

/// #app-controls on screen, the control `label` of it, with `confirm` put on it.
fn app_control(label: &str, confirm: Option<Confirm>) -> (Runtime<State>, String, ControlRow) {
    let env = Env::new(true, 1.0);
    let mut rt = Runtime::new(demo_state(), ui::view, (1200.0, 2600.0), env);
    rt.on_key = Some(ui::on_key);
    rt.frame(0.0);
    rt.frame(1.0 / 60.0);
    rt.click("CDEMOAPP");
    let find = |s: &State| {
        let rows = &s.view_state().messages;
        rows.iter().find_map(|m| labelled(m, label))
    };
    wait(&mut rt, "#app-controls", |s| find(s).is_some());
    let (key, mut c) = find(&rt.state).expect("the control");
    c.control.confirm = confirm;
    put_confirm(&mut rt, label, c.control.confirm.clone());
    (rt, key, c)
}

/// Puts `confirm` on the control `label`: core's next view has it as the demo does, without one.
fn put_confirm(rt: &mut Runtime<State>, label: &str, confirm: Option<Confirm>) {
    let mut v = rt.state.view_state().clone();
    for m in &mut v.messages {
        for b in &mut Arc::make_mut(m).blocks {
            let BlockRow::Actions(list) = b else { continue };
            for c in list.iter_mut().filter(|c| c.control.label == label) {
                c.control.confirm = confirm.clone();
            }
        }
    }
    rt.state.publish_view(Arc::new(v));
    rt.invalidate();
    settle(rt);
}

/// Waits for the open menu to fit `done`.
fn menu(rt: &mut Runtime<State>, what: &str, done: impl Fn(&OpenMenu) -> bool) {
    wait(rt, what, |s| {
        s.view_state().control_menu.as_deref().is_some_and(&done)
    });
}

fn ready(m: &OpenMenu) -> bool {
    matches!(m.state, MenuState::Ready(_))
}

#[test]
fn several_picks_are_sent_once_when_the_menu_closes_and_not_when_unchanged() {
    let (mut rt, key, _) = app_control("Toppings", None);

    // Picked and taken back: nothing changed, nothing goes.
    rt.click(&key);
    menu(&mut rt, "the toppings", ready);
    rt.click("control-pop-row-0");
    menu(&mut rt, "one pick", |m| m.picked.len() == 1);
    rt.click("control-pop-chip-remove-0");
    menu(&mut rt, "no pick", |m| m.picked.is_empty());
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);
    assert!(!has_key(&rt, "control-pop"));
    // Core has nothing to send for it.
    let before = uses(&rt).len();

    // Two picks by keys: nothing goes before the menu closes.
    rt.click(&key);
    menu(&mut rt, "the toppings again", |m| {
        ready(m) && m.picked.is_empty()
    });
    press(&mut rt, Key::Enter, Mods::NONE);
    menu(&mut rt, "one pick", |m| m.picked.len() == 1);
    press(&mut rt, Key::Down, Mods::NONE);
    press(&mut rt, Key::Enter, Mods::NONE);
    menu(&mut rt, "two picks", |m| m.picked.len() == 2);
    assert_eq!(uses(&rt).len(), before, "sent before the menu closed");
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);
    let sent = uses(&rt);
    let close = Command::CloseControlMenu {
        send: true,
        confirmed: false,
    };
    assert_eq!(sent.len(), before + 1, "{sent:?}");
    assert_eq!(format!("{:?}", sent[before]), format!("{close:?}"));
}

#[test]
fn a_searched_pick_is_sent_once_after_its_confirm_and_not_on_cancel() {
    let ask = Confirm {
        title: Some("Move?".into()),
        text: Vec::new(),
        confirm: "Move".into(),
        deny: "Keep".into(),
        danger: false,
    };
    let (mut rt, key, c) = app_control("Project", Some(ask));
    let found = |m: &OpenMenu| m.query.0 == "bor" && ready(m);

    for confirmed in [false, true] {
        put_confirm(&mut rt, "Project", c.control.confirm.clone());
        rt.click(&key);
        menu(&mut rt, "the projects", ready);
        type_text(&mut rt, "bor");
        menu(&mut rt, "the search", found);
        press(&mut rt, Key::Enter, Mods::NONE);
        settle(&mut rt);
        assert!(uses(&rt).is_empty(), "sent before the confirm");
        if confirmed {
            press(&mut rt, Key::Enter, Mods::NONE);
        } else {
            rt.click("app-use-confirm-cancel");
        }
        settle(&mut rt);
        assert!(!has_key(&rt, "app-use-confirm"));
        assert_eq!(uses(&rt).len(), usize::from(confirmed));
    }
    let sent = uses(&rt);
    let [Command::UseControl { id, choice, .. }] = sent.as_slice() else {
        panic!("one use: {sent:?}");
    };
    assert_eq!(Some(id), c.control.id.as_ref());
    let Choice::Options(keys) = choice else {
        panic!("options: {choice:?}");
    };
    assert!(matches!(keys.as_slice(), [OptionKey::Found { .. }]));
}

#[test]
fn a_date_picked_in_the_calendar_is_sent_once_after_its_confirm_and_not_on_cancel() {
    let ask = Confirm {
        title: Some("Move?".into()),
        text: Vec::new(),
        confirm: "Move".into(),
        deny: "Keep".into(),
        danger: false,
    };
    let (mut rt, key, c) = app_control("Date", Some(ask));

    for confirmed in [false, true] {
        rt.click(&key);
        settle(&mut rt);
        rt.click("app-calendar-day-2026-12-21");
        settle(&mut rt);
        assert!(uses(&rt).is_empty(), "sent before the confirm");
        if confirmed {
            press(&mut rt, Key::Enter, Mods::NONE);
        } else {
            rt.click("app-use-confirm-cancel");
        }
        settle(&mut rt);
        assert!(!has_key(&rt, "app-picker"));
        assert_eq!(uses(&rt).len(), usize::from(confirmed));
    }
    let sent = uses(&rt);
    let [Command::UseControl { id, choice, .. }] = sent.as_slice() else {
        panic!("one use: {sent:?}");
    };
    assert_eq!(Some(id), c.control.id.as_ref());
    let day = chrono::NaiveDate::from_ymd_opt(2026, 12, 21).unwrap();
    assert_eq!(*choice, Choice::Date(day));
}

#[test]
fn a_typed_time_that_cannot_be_read_sends_nothing() {
    let (mut rt, key, _) = app_control("Time", None);
    rt.click(&key);
    settle(&mut rt);
    type_text(&mut rt, "25:00");
    press(&mut rt, Key::Enter, Mods::NONE);
    settle(&mut rt);
    assert!(has_key(&rt, "app-picker-error"));
    assert!(uses(&rt).is_empty());
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);
    assert!(!has_key(&rt, "app-picker"));
    assert!(uses(&rt).is_empty());
}
