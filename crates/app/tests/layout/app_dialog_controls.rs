//! The controls of the dialog an app opens, headless on the demo: menus, pickers, confirm,
//! radios, clear and the stack.

use crate::support;

use rune::{Key, Mods, Runtime};
use rusty_slack::ui::State;
use slack_core::dialogs::view_data::{DialogRow, InputField, Phase};
use slack_core::interact::Choice;
use slack_core::{BlockRow, Command, MessageRow};
use std::time::{Duration, Instant};
use support::dialog::{dialog, field, open_on, publish, runtime, wake};
use support::{
    count, demo_state, focused_key, has_key, info, press, settle, topmost_in, type_text,
};

/// The element key of the control `action` of block `block`, outside a field.
fn control(rt: &Runtime<State>, block: &str, action: &str) -> String {
    let key = dialog(&rt.state).expect("a dialog").key;
    format!("app-dialog-{key}-{block}-{action}")
}

/// Scrolls the dialog's body to `key` and clicks it.
fn click(rt: &mut Runtime<State>, key: &str) {
    let at = key.to_string();
    rt.update(|_, tx| tx.scroll_into_view(at));
    settle(rt);
    rt.click(key);
    wake(rt, "the click", |_| true);
}

fn uses(rt: &Runtime<State>) -> usize {
    count(rt, |c| matches!(c, Command::UseControl { .. }))
}

/// Whether the menu closes sent so far asked to send their picks.
fn closes(rt: &Runtime<State>) -> Vec<bool> {
    let sent = rt.state.sent_commands().iter();
    sent.filter_map(|c| match c {
        Command::CloseControlMenu { send, .. } => Some(*send),
        _ => None,
    })
    .collect()
}

/// Waits for `key` to show: core answers on its own thread.
fn shown(rt: &mut Runtime<State>, key: &str) {
    wait_for_key(rt, key, true);
}

/// As [`shown`], for `key` to go.
fn gone(rt: &mut Runtime<State>, key: &str) {
    wait_for_key(rt, key, false);
}

fn wait_for_key(rt: &mut Runtime<State>, key: &str, there: bool) {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        rt.update(|s, tx| s.wake_refresh(tx, false));
        settle(rt);
        if has_key(rt, key) == there {
            return;
        }
        assert!(Instant::now() < deadline, "{key}: still waiting");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// A message of #app-controls with button `label`: the button's key.
fn button_of(s: &State, label: &str) -> Option<String> {
    s.view_state().messages.iter().find_map(|m| {
        m.blocks.iter().enumerate().find_map(|(i, b)| {
            let BlockRow::Actions(list) = b else {
                return None;
            };
            let j = list.iter().position(|c| c.control.label == label)?;
            Some(format!("block-m-{}-{i}-control-{j}", m.ts))
        })
    })
}

#[test]
fn a_dialog_opened_by_its_button_is_filled_in_refused_changed_and_sent() {
    let mut rt = runtime(demo_state());
    wake(&mut rt, "the channels", |s| {
        s.view_state().selected.is_some()
    });
    rt.click("CDEMOAPP");
    wake(&mut rt, "the button", |s| {
        button_of(s, "Book a room").is_some()
    });
    let button = button_of(&rt.state, "Book a room").unwrap();
    rt.click(&button);
    wake(&mut rt, "the form", |s| {
        dialog(s).is_some_and(|d| d.phase == Phase::Ready && d.app.is_some())
    });
    type_text(&mut rt, " and review");
    let room = field(&rt, "room");
    // Harbour is taken, Orchard is free.
    click(&mut rt, &room);
    click(&mut rt, &format!("{room}-option-0"));
    click(&mut rt, "app-dialog-submit");
    wake(&mut rt, "the refusal", |s| {
        dialog(s).is_some_and(|d| d.first_error.is_some() && d.phase == Phase::Ready)
    });
    assert!(has_key(&rt, &format!("{room}-error")));
    click(&mut rt, &room);
    click(&mut rt, &format!("{room}-option-2"));
    click(&mut rt, "app-dialog-submit");
    wake(&mut rt, "the dialog gone", |s| dialog(s).is_none());
    wake(&mut rt, "the message", |s| {
        let said = |m: &MessageRow| {
            let text = format!("{:?}", m.blocks);
            text.contains("Booked ") && text.contains("Orchard") && text.contains("and review")
        };
        s.view_state().messages.iter().any(|m| said(m))
    });
}

#[test]
fn escape_closes_what_the_dialog_opened_before_the_dialog() {
    let mut rt = open_on(demo_state(), "dialog-controls");
    let fields = [
        ("floor", "block-menu"),
        ("equipment", "control-pop"),
        ("project", "control-pop"),
        ("remind", "app-picker"),
        ("starts", "app-picker"),
        ("doors-open", "app-picker"),
    ];
    let mut opened: Vec<(String, &str)> = fields
        .iter()
        .map(|(block, surface)| (field(&rt, block), *surface))
        .collect();
    opened.push((control(&rt, "more", "overflow"), "block-menu"));
    opened.push((control(&rt, "buttons", "check"), "app-use-confirm"));
    for (key, surface) in opened {
        click(&mut rt, &key);
        shown(&mut rt, surface);
        // Over the dialog's scrim: its own surface is on top at its middle.
        let r = info(&rt, surface).expect("the surface").rect;
        assert!(
            topmost_in(&rt, r[0] + r[2] / 2.0, r[1] + r[3] / 2.0, surface),
            "{surface} of {key} is under the dialog"
        );
        press(&mut rt, Key::Escape, Mods::NONE);
        wake(&mut rt, "the close", |_| true);
        assert!(!has_key(&rt, surface), "{surface} of {key} stayed");
        assert!(dialog(&rt.state).is_some(), "Escape on {key} closed all");
        let focused = focused_key(&rt).unwrap_or_default();
        assert!(focused.starts_with("app-dialog-"), "{key}: {focused}");
    }
    assert_eq!(uses(&rt), 0);
    press(&mut rt, Key::Escape, Mods::NONE);
    wake(&mut rt, "the dialog gone", |s| dialog(s).is_none());
}

#[test]
fn what_a_dialog_opened_goes_with_it_or_its_control_and_sends_nothing() {
    for (block, action, surface) in [
        ("floor", "floor", "block-menu"),
        ("equipment", "equipment", "control-pop"),
        ("starts", "starts", "app-picker"),
        ("buttons", "check", "app-use-confirm"),
    ] {
        for whole in [true, false] {
            let mut rt = open_on(demo_state(), "dialog-controls");
            let key = control(&rt, block, action);
            click(&mut rt, &key);
            shown(&mut rt, surface);
            if surface == "control-pop" {
                shown(&mut rt, "control-pop-row-0");
                rt.click("control-pop-row-0");
                shown(&mut rt, "control-pop-chip-0");
            }
            if whole {
                let mut v = rt.state.view_state().clone();
                v.dialog = None;
                rt.state.publish_view(std::sync::Arc::new(v));
                rt.invalidate();
                settle(&mut rt);
            } else {
                publish(&mut rt, |d| {
                    for row in &mut d.rows {
                        match row {
                            DialogRow::Controls(list) => {
                                list.iter_mut().for_each(|c| c.enabled = false);
                            }
                            DialogRow::Input(input) => {
                                if let InputField::Control(c) = &mut input.field {
                                    c.enabled = false;
                                }
                            }
                            _ => {}
                        }
                    }
                });
            }
            assert!(!has_key(&rt, surface), "{surface} stayed (whole: {whole})");
            assert_eq!(uses(&rt), 0, "{surface}");
            assert!(!closes(&rt).contains(&true), "{surface} sent its picks");
        }
    }
}

/// Radios that report each choice: arrows only move, Space chooses. Others: arrows choose.
#[test]
fn arrows_choose_only_in_radios_that_do_not_report() {
    let mut rt = open_on(demo_state(), "dialog-controls");
    for (block, sent_by_arrow) in [("told", 0), ("kept", 1)] {
        let before = uses(&rt);
        let group = field(&rt, block);
        let first = format!("{group}-option-0");
        rt.update(|_, tx| {
            tx.scroll_into_view(first.clone());
            tx.focus(first.clone(), true);
        });
        settle(&mut rt);
        press(&mut rt, Key::Down, Mods::NONE);
        wake(&mut rt, "the arrow", |_| true);
        assert_eq!(focused_key(&rt), Some(format!("{group}-option-1")));
        assert_eq!(uses(&rt) - before, sent_by_arrow, "{block}");
    }
    let group = field(&rt, "told");
    rt.update(|_, tx| tx.focus(format!("{group}-option-1"), true));
    settle(&mut rt);
    let before = uses(&rt);
    press(&mut rt, Key::Text(" ".into()), Mods::NONE);
    wake(&mut rt, "the space", |_| true);
    assert_eq!(uses(&rt) - before, 1);
}

#[test]
fn an_overflow_and_a_button_work_and_back_and_x_leave_the_stack() {
    let mut rt = open_on(demo_state(), "dialog-controls");
    let more = control(&rt, "more", "overflow");
    click(&mut rt, &more);
    shown(&mut rt, "block-menu");
    rt.click(&format!("{more}-option-0"));
    wake(&mut rt, "the pick", |s| {
        dialog(s).is_some_and(|d| d.phase == Phase::Ready)
    });
    assert_eq!(uses(&rt), 1);
    let link = control(&rt, "buttons", "plan");
    click(&mut rt, &link);
    assert_eq!(uses(&rt), 1, "a link button told the app");

    let under = dialog(&rt.state).unwrap().key;
    for leave in ["app-dialog-back", "app-dialog-x"] {
        // The use above may still hold the dialog's controls.
        wake(&mut rt, "the button usable", |s| {
            dialog(s).is_some_and(|d| {
                d.rows
                    .iter()
                    .any(|r| matches!(r, DialogRow::Controls(l) if l.iter().all(|c| c.enabled)))
            })
        });
        let add = control(&rt, "buttons", "dialog-second");
        click(&mut rt, &add);
        wake(&mut rt, "the second", |s| {
            dialog(s).is_some_and(|d| d.depth == 2)
        });
        assert!(has_key(&rt, "app-dialog-back"));
        rt.click(leave);
        if leave == "app-dialog-back" {
            wake(&mut rt, "the one under", |s| {
                dialog(s).is_some_and(|d| d.key == under && d.depth == 1)
            });
        } else {
            wake(&mut rt, "all gone", |s| dialog(s).is_none());
        }
    }
}

/// The choices of the `UseControl`s sent so far.
fn chosen(rt: &Runtime<State>) -> Vec<Choice> {
    let sent = rt.state.sent_commands().iter();
    sent.filter_map(|c| match c {
        Command::UseControl { choice, .. } => Some(choice.clone()),
        _ => None,
    })
    .collect()
}

#[test]
fn an_optional_menu_picker_and_radios_can_be_emptied() {
    let mut rt = open_on(demo_state(), "dialog-controls");
    for block in ["backup", "remind"] {
        let key = field(&rt, block);
        let x = format!("{key}-clear");
        click(&mut rt, &x);
        gone(&mut rt, &x);
        // The x opens nothing, and its box takes the focus.
        assert!(!has_key(&rt, "block-menu") && !has_key(&rt, "app-picker"));
        assert_eq!(focused_key(&rt), Some(key));
    }
    assert_eq!(chosen(&rt), [Choice::Cleared, Choice::Cleared]);
    // By keys too.
    let room = field(&rt, "floor");
    assert!(!has_key(&rt, &format!("{room}-clear")), "nothing chosen");
    click(&mut rt, &room);
    shown(&mut rt, "block-menu");
    rt.click(&format!("{room}-option-1"));
    let x = format!("{room}-clear");
    shown(&mut rt, &x);
    rt.update(|_, tx| tx.focus(x.clone(), true));
    settle(&mut rt);
    press(&mut rt, Key::Enter, Mods::NONE);
    gone(&mut rt, &x);
    assert!(!has_key(&rt, "block-menu"));
    assert_eq!(chosen(&rt).last(), Some(&Choice::Cleared));

    let mut rt = open_on(demo_state(), "dialog-long");
    let travel = field(&rt, "travel");
    let clear = format!("{travel}-clear");
    assert!(!has_key(&rt, &clear), "nothing chosen yet");
    click(&mut rt, &format!("{travel}-option-1"));
    shown(&mut rt, &clear);
    click(&mut rt, &clear);
    gone(&mut rt, &clear);
    assert_eq!(chosen(&rt).last(), Some(&Choice::Cleared));
    assert_eq!(focused_key(&rt), Some(format!("{travel}-option-0")));
}

/// What the app would show for a Slack link is under the dialog.
#[test]
fn a_slack_link_in_a_dialog_opens_in_the_browser() {
    let mut rt = open_on(demo_state(), "dialog-controls");
    let workspace = rt.state.view_state().workspace_url.clone();
    let host = workspace
        .trim_start_matches("https://")
        .trim_end_matches('/');
    let link = format!("https://{host}/archives/CDEMOAPP");
    let url = link.clone();
    publish(&mut rt, |d| {
        for row in &mut d.rows {
            if let DialogRow::Controls(list) = row {
                for c in list.iter_mut().filter(|c| c.link.is_some()) {
                    c.link = Some(url.clone());
                }
            }
        }
    });
    let opened = |rt: &Runtime<State>| count(rt, |c| matches!(c, Command::OpenLinked { .. }));
    let before = opened(&rt);
    let plan = control(&rt, "buttons", "plan");
    click(&mut rt, &plan);
    assert_eq!(rt.take_url_requests(), [link]);
    assert_eq!(opened(&rt), before);
}
