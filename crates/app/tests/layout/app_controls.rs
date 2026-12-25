//! Using a control of an app's message, headless on the demo: open a menu, pick, confirm or
//! close, one command goes out.

use crate::support;

use rune::{Env, Key, Mods, Runtime};
use rusty_slack::ui::{self, State};
use slack_core::interact::control::{Confirm, Control, Kind};
use slack_core::interact::menu::{MenuState, OpenMenu};
use slack_core::interact::{Choice, OptionKey};
use slack_core::{BlockRow, Command, ControlRow, MessageRow};
use std::sync::Arc;
use support::{demo_state, focused_key, has_key, press, settle, type_text, wait};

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
    app_control_on(demo_state(), label, confirm)
}

fn app_control_on(
    state: State,
    label: &str,
    confirm: Option<Confirm>,
) -> (Runtime<State>, String, ControlRow) {
    let env = Env::new(true, 1.0);
    let mut rt = Runtime::new(state, ui::view, (1200.0, 2600.0), env);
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

/// The sends and drops of a menu's picks.
fn closes(rt: &Runtime<State>) -> Vec<bool> {
    let sent = rt.state.sent_commands().iter();
    sent.filter_map(|c| match c {
        Command::CloseControlMenu { send, .. } => Some(*send),
        _ => None,
    })
    .collect()
}

fn named(rt: &Runtime<State>, label: &str) -> (String, ControlRow) {
    let rows = &rt.state.view_state().messages;
    rows.iter()
        .find_map(|m| labelled(m, label))
        .expect("the control")
}

/// The first control of kind `kind` on screen: its key.
fn of_kind(rt: &Runtime<State>, kind: Kind) -> String {
    let rows = &rt.state.view_state().messages;
    rows.iter()
        .find_map(|m| {
            m.blocks.iter().enumerate().find_map(|(i, b)| {
                let BlockRow::Actions(list) = b else {
                    return None;
                };
                let j = list.iter().position(|c| c.control.kind == kind)?;
                Some(format!("block-m-{}-{i}-control-{j}", m.ts))
            })
        })
        .expect("a control of the kind")
}

/// Publishes the view with `change` made to every control labelled `label`.
fn change(rt: &mut Runtime<State>, label: &str, change: impl Fn(&mut Control)) {
    let mut v = rt.state.view_state().clone();
    for m in &mut v.messages {
        for b in &mut Arc::make_mut(m).blocks {
            let BlockRow::Actions(list) = b else { continue };
            for c in list.iter_mut().filter(|c| c.control.label == label) {
                change(&mut c.control);
            }
        }
    }
    rt.state.publish_view(Arc::new(v));
    rt.invalidate();
    settle(rt);
}

/// Opens the toppings and picks the first one.
fn pick_a_topping(rt: &mut Runtime<State>, key: &str) {
    rt.click(key);
    menu(rt, "the toppings", ready);
    rt.click("control-pop-row-0");
    menu(rt, "one pick", |m| m.picked.len() == 1);
}

#[test]
fn a_modal_over_a_menu_drops_its_picks() {
    let (mut rt, key, _) = app_control("Toppings", None);
    pick_a_topping(&mut rt, &key);
    press(&mut rt, Key::Command('k'), Mods::CMD);
    settle(&mut rt);
    assert!(!has_key(&rt, "control-pop"));
    assert_eq!(closes(&rt), [false]);
    press(&mut rt, Key::Escape, Mods::NONE);
    wait(&mut rt, "the menu gone", |s| {
        s.view_state().control_menu.is_none()
    });
    rt.click(&key);
    menu(&mut rt, "the toppings again", ready);
    let open = rt.state.view_state().control_menu.clone().expect("open");
    assert!(open.picked.is_empty(), "the unsent pick came back");
}

#[test]
fn a_workspace_switch_drops_menus_and_pickers_for_good() {
    for (label, surface) in [
        ("Toppings", "control-pop"),
        ("Date", "app-picker"),
        ("More actions", "block-menu"),
    ] {
        // Two workspaces, to switch between.
        let mut state = State::demo(None, false, chrono_tz::Tz::UTC, None);
        state.record_commands();
        let (mut rt, key, _) = app_control_on(state, label, None);
        rt.click(&key);
        settle(&mut rt);
        assert!(has_key(&rt, surface), "{surface} not open");
        press(&mut rt, Key::Command('2'), Mods::CMD);
        wait(&mut rt, "the other workspace", |s| {
            s.view_state().selected.as_deref() != Some("CDEMOAPP")
        });
        press(&mut rt, Key::Command('1'), Mods::CMD);
        wait(&mut rt, "the way back", |s| {
            s.view_state().selected.as_deref() == Some("CDEMOAPP")
        });
        assert!(!has_key(&rt, surface), "{surface} came back");
    }
}

#[test]
fn a_busy_control_keeps_the_focus_and_does_nothing() {
    let (mut rt, key, _) = app_control("Ask later", None);
    rt.update(|_, tx| tx.focus(key.clone(), true));
    settle(&mut rt);
    change(&mut rt, "Ask later", |c| {
        c.busy = true;
        c.enabled = false;
    });
    assert_eq!(focused_key(&rt).as_deref(), Some(key.as_str()));
    press(&mut rt, Key::Enter, Mods::NONE);
    settle(&mut rt);
    assert!(uses(&rt).is_empty());
}

#[test]
fn arrows_move_between_radios_and_only_space_sends() {
    let (mut rt, _, _) = app_control("Ask later", None);
    let key = of_kind(&rt, Kind::Radios);
    rt.update(|_, tx| tx.focus(format!("{key}-option-1"), true));
    settle(&mut rt);
    press(&mut rt, Key::Down, Mods::NONE);
    settle(&mut rt);
    assert_eq!(focused_key(&rt), Some(format!("{key}-option-2")));
    assert!(uses(&rt).is_empty(), "an arrow sent");
    press(&mut rt, Key::Text(" ".into()), Mods::NONE);
    settle(&mut rt);
    assert_eq!(uses(&rt).len(), 1);
}

#[test]
fn a_menu_and_a_confirm_close_when_their_control_changes() {
    let ask = Confirm {
        title: Some("Sure?".into()),
        text: Vec::new(),
        confirm: "Yes".into(),
        deny: "No".into(),
        danger: false,
    };
    let (mut rt, key, _) = app_control("More actions", None);
    let other = named(&rt, "Ask later").1.control.stamp;
    rt.click(&key);
    settle(&mut rt);
    assert!(has_key(&rt, "block-menu"));
    change(&mut rt, "More actions", |c| c.stamp = other);
    assert!(!has_key(&rt, "block-menu"), "the menu stayed");

    put_confirm(&mut rt, "Ask later", Some(ask));
    let (key, _) = named(&rt, "Ask later");
    rt.click(&key);
    settle(&mut rt);
    assert!(has_key(&rt, "app-use-confirm"));
    let changed = named(&rt, "Toppings").1.control.stamp;
    change(&mut rt, "Ask later", |c| c.stamp = changed);
    assert!(!has_key(&rt, "app-use-confirm"), "the confirm stayed");
    assert!(uses(&rt).is_empty());
}

/// Steps until the element keyed `key` is there: core answers on its own thread.
fn until_shown(rt: &mut Runtime<State>, key: &str) {
    for _ in 0..400 {
        rt.state.refresh();
        rt.invalidate();
        settle(rt);
        if has_key(rt, key) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    panic!("no {key}");
}

/// The people menu that asks first, one person picked; also the view from before the pick.
fn people_to_tell() -> (Runtime<State>, Arc<slack_core::ViewState>) {
    let ask = Confirm {
        title: Some("Tell them?".into()),
        text: Vec::new(),
        confirm: "Tell".into(),
        deny: "Cancel".into(),
        danger: false,
    };
    let (mut rt, key, _) = app_control("People to tell", Some(ask));
    rt.click(&key);
    menu(&mut rt, "the people", ready);
    let before = Arc::new(rt.state.view_state().clone());
    rt.click("control-pop-row-0");
    menu(&mut rt, "one pick", |m| m.picked.len() == 1);
    (rt, before)
}

#[test]
fn a_pick_closed_before_its_view_still_asks() {
    let (mut rt, before) = people_to_tell();
    // Escape lands while the app still draws the menu without the pick.
    rt.state.publish_view(before);
    press(&mut rt, Key::Escape, Mods::NONE);
    wait(&mut rt, "the pick", |s| {
        s.view_state()
            .control_menu
            .as_ref()
            .is_none_or(|m| !m.picked.is_empty())
    });
    settle(&mut rt);
    assert!(has_key(&rt, "app-use-confirm"), "the pick was lost");
}

#[test]
fn a_confirm_dropped_with_its_message_closes_the_menu() {
    let (mut rt, _) = people_to_tell();
    press(&mut rt, Key::Escape, Mods::NONE);
    until_shown(&mut rt, "app-use-confirm");
    let mut v = rt.state.view_state().clone();
    v.messages.clear();
    rt.state.publish_view(Arc::new(v));
    rt.invalidate();
    settle(&mut rt);
    assert!(!has_key(&rt, "app-use-confirm"));
    assert_eq!(closes(&rt).last(), Some(&false));
}
