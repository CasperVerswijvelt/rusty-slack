//! Using a control of an app's message, headless on the demo's #links: open a select, pick,
//! confirm, one command goes out.

mod support;

use rune::{Env, Key, Mods, Runtime};
use rusty_slack::ui::{self, State};
use slack_core::interact::control::{Confirm, Kind};
use slack_core::interact::{Choice, OptionKey};
use slack_core::{BlockRow, Command, ControlRow, MessageRow};
use std::sync::Arc;
use support::{demo_state, has_key, press, settle, wait};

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
    sent.filter(|c| matches!(c, Command::UseControl { .. }))
        .cloned()
        .collect()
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
