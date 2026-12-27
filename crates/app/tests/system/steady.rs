//! The `settle` of these tests: it shows what core made of the last input, however slow core is,
//! and leaves a view a test made itself.

use crate::support::*;
use rune::{Runtime, Tx};
use rusty_slack::ui::State;
use slack_core::Command;
use std::time::Duration;

const CHANNEL: &str = "CDEMOGEN";

fn selected(rt: &Runtime<State>) -> Option<&str> {
    rt.state.view_state().selected.as_deref()
}

#[test]
fn a_slow_core_has_answered() {
    slack_core::set_core_delay(Duration::from_millis(100));
    let mut rt = demo_runtime();
    settle(&mut rt);
    assert_ne!(selected(&rt), Some(CHANNEL));
    rt.click(CHANNEL);
    settle(&mut rt);
    assert_eq!(selected(&rt), Some(CHANNEL));
    let newest = rt.state.view_state().messages.last().unwrap().ts.clone();
    assert!(has_key(&rt, &newest), "the answer is not drawn");
}

#[test]
fn a_view_a_test_made_stays_until_the_next_wake() {
    let mut rt = demo_runtime();
    settle(&mut rt);
    rt.state.edit_view(|v| v.workspace_name = "Made up".into());
    rt.state.send(Command::OpenChannel(CHANNEL.into()));
    settle(&mut rt);
    assert_eq!(rt.state.view_state().workspace_name, "Made up");
    rt.update(|s, tx: &mut Tx| s.wake_refresh(tx, false));
    assert_ne!(rt.state.view_state().workspace_name, "Made up");
    assert_eq!(selected(&rt), Some(CHANNEL));
}
