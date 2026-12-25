//! Back and forward through the places visited: the buttons and the keys. Headless, on demo data.

use rune::{Key, Mods, Runtime};
use rusty_slack::ui::State;

use crate::support;
use support::{demo_runtime_keys, press, step, wait};

fn open(rt: &mut Runtime<State>, id: &'static str) {
    rt.click(id);
    wait(rt, id, |s| s.view_state().selected.as_deref() == Some(id));
}

fn selected(rt: &Runtime<State>) -> String {
    rt.state.view_state().selected.clone().unwrap_or_default()
}

fn settled(rt: &mut Runtime<State>, id: &'static str) {
    for _ in 0..60 {
        step(rt, 1.0 / 60.0);
    }
    wait(rt, id, |s| s.view_state().selected.as_deref() == Some(id));
}

#[test]
fn cmd_brackets_step_back_and_forward() {
    let mut rt = demo_runtime_keys();
    open(&mut rt, "CDEMOENG");
    open(&mut rt, "CDEMOGEN");
    press(&mut rt, Key::Command('['), Mods::CMD);
    settled(&mut rt, "CDEMOENG");
    assert_eq!(selected(&rt), "CDEMOENG");
    press(&mut rt, Key::Command(']'), Mods::CMD);
    settled(&mut rt, "CDEMOGEN");
    assert_eq!(selected(&rt), "CDEMOGEN");
}

#[test]
fn the_back_button_steps_back() {
    let mut rt = demo_runtime_keys();
    open(&mut rt, "CDEMOENG");
    open(&mut rt, "CDEMOGEN");
    rt.click("nav-back");
    settled(&mut rt, "CDEMOENG");
    assert_eq!(selected(&rt), "CDEMOENG");
}
