//! A run of join and leave lines is one row: the keys, a jump and a live join.

use crate::support;
use rune::{Key, Mods, Runtime};
use rusty_slack::ui::State;
use slack_core::{Command, MessageRow};
use std::sync::Arc;
use support::{demo_runtime_keys, has_key, info, press, settle, wait};

const CH: &str = "CDEMOANN";

fn key(rt: &mut Runtime<State>, key: Key) {
    press(rt, key, Mods::NONE);
    settle(rt);
}

fn open() -> Runtime<State> {
    let mut rt = demo_runtime_keys();
    rt.click(CH);
    wait(&mut rt, "the channel", |s| {
        s.view_state().messages.iter().any(|m| m.run.is_some())
    });
    settle(&mut rt);
    rt
}

fn rows(rt: &Runtime<State>) -> Vec<Arc<MessageRow>> {
    rt.state.view_state().messages.clone()
}

/// The place of the newest run.
fn last_run(rows: &[Arc<MessageRow>]) -> usize {
    rows.iter().rposition(|m| m.run.is_some()).expect("a run")
}

fn focused(rt: &Runtime<State>) -> String {
    let ts = rt.state.focused_message();
    ts.expect("a focused message").to_string()
}

#[test]
fn the_arrow_keys_pass_a_run_in_one_step_and_no_message_key_applies() {
    let mut rt = open();
    press(&mut rt, Key::Up, Mods::SHIFT);
    settle(&mut rt);
    let all = rows(&rt);
    let run = last_run(&all);
    for _ in run + 1..all.len() {
        key(&mut rt, Key::Up);
    }
    assert_eq!(focused(&rt), all[run].ts);
    assert!(has_key(&rt, all[run].key()), "scrolled into view");
    rt.state.record_commands();
    for k in ['r', 'e', 't', 'u', 'a', 'p', 'f'] {
        key(&mut rt, Key::Command(k));
    }
    assert_eq!(rt.state.picker_message(), None);
    assert_eq!(rt.state.sent_commands(), Vec::<Command>::new());
    assert_eq!(focused(&rt), all[run].ts);
    key(&mut rt, Key::Up);
    assert_eq!(focused(&rt), all[run - 1].ts);
    key(&mut rt, Key::Down);
    key(&mut rt, Key::Down);
    assert_eq!(focused(&rt), all[run + 1].ts);
}

#[test]
fn a_jump_to_a_hidden_message_lands_on_its_row() {
    let mut rt = open();
    let all = rows(&rt);
    let run = &all[last_run(&all)];
    let hidden = run.oldest_ts().to_string();
    assert_ne!(hidden, run.ts);
    rt.state.send(Command::JumpToMessage {
        channel: CH.into(),
        ts: hidden,
        thread_ts: None,
    });
    wait(&mut rt, "the tint", |s| s.view_state().highlight.is_some());
    settle(&mut rt);
    let row = info(&rt, run.key()).expect("the run's row");
    let tint = info(&rt, "flash").expect("a tint");
    assert!(
        tint.path.starts_with(&row.path),
        "{} {}",
        tint.path,
        row.path
    );
}

#[test]
fn a_live_join_extends_the_row_in_place() {
    let mut rt = open();
    let before = rows(&rt).len();
    let team = rt.state.view_state().team_id.clone();
    let join = |rt: &mut Runtime<State>, n: usize| {
        rt.state.demo_tick_in(&team);
        wait(rt, "the join", |s| {
            let newest = s.view_state().messages.last().cloned();
            newest.is_some_and(|m| m.all_ts().count() == n)
                && s.view_state().messages.len() == before + 1
        });
        settle(rt);
        rows(rt).pop().expect("a row")
    };
    let one = join(&mut rt, 1);
    press(&mut rt, Key::Up, Mods::SHIFT);
    settle(&mut rt);
    let at = info(&rt, one.key()).expect("the single row").rect;
    let two = join(&mut rt, 2);
    assert_eq!(two.key(), one.key(), "the same row");
    assert_eq!(focused(&rt), two.ts, "the focus stays on it");
    let now = info(&rt, two.key()).expect("the run's row").rect;
    assert!(
        (now[1] + now[3] - (at[1] + at[3])).abs() < 1.0,
        "{at:?} {now:?}"
    );
    let three = join(&mut rt, 3);
    assert_eq!(three.key(), one.key());
}
