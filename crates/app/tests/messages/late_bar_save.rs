//! A list a little above its end, where the bookmarks bar lands late together with a save or an
//! edit: the newest message stays where it is. The demo hold is process wide: nextest gives each
//! test its own process.

use crate::support;
use rune::{Runtime, Tx};
use rusty_slack::ui::State;
use slack_core::{Command, ViewState};
use std::time::{Duration, Instant};
use support::{demo_runtime, hover, info, message_rows, settle, step};

const LIST: &str = "message-list";
const CHANNEL: &str = "CDEMOGEN";

#[derive(Clone, Copy, Debug)]
enum Change {
    SaveNewest,
    SaveOlder,
    /// A message under the visible part of the list, saved from elsewhere.
    SaveBelow,
    Edit,
}

fn wake(rt: &mut Runtime<State>) {
    std::thread::sleep(Duration::from_millis(10));
    rt.update(|s, tx: &mut Tx| s.wake_refresh(tx, false));
}

/// #general drawn and still, `from_end` points above its end, its bookmarks held back.
fn open(from_end: f64) -> Runtime<State> {
    slack_core::set_demo_hold(true);
    let mut rt = demo_runtime();
    rt.click(CHANNEL);
    let mut quiet = 0;
    let mut last = 0;
    let deadline = Instant::now() + Duration::from_secs(20);
    while quiet < 8 {
        assert!(Instant::now() < deadline, "the channel never loaded");
        wake(&mut rt);
        let v = rt.state.view_state();
        let n = v.messages.len();
        let shown = v.selected.as_deref() == Some(CHANNEL) && n > 0;
        quiet = if shown && n == last { quiet + 1 } else { 0 };
        last = n;
    }
    rt.settle_all();
    settle(&mut rt);
    let to = rt.scroll_max_f64(LIST).unwrap().1 - from_end;
    rt.update(|_, tx| tx.scroll_to_instant(LIST, 0.0, to as f32));
    rt.settle_all();
    settle(&mut rt);
    assert!(rt.state.view_state().bookmarks.is_empty(), "too early");
    rt
}

/// A message wholly inside the list, well clear of the bar to come and of the composer.
fn shown_row(rt: &Runtime<State>) -> String {
    let l = info(rt, LIST).unwrap().rect;
    let inside = |r: [f32; 4]| r[1] >= l[1] + 100.0 && r[1] + r[3] <= l[1] + l[3] - 150.0;
    let mut rows = message_rows(rt).into_iter();
    rows.find(|(_, r)| inside(*r)).expect("a row on screen").0
}

fn run(change: Change, from_end: f64) -> Vec<String> {
    let mut rt = open(from_end);
    let v = rt.state.view_state();
    let newest = v.messages.last().unwrap().ts.clone();
    let older = v.messages.iter().rev().nth(1).unwrap().ts.clone();
    let own = v.last_own_ts.clone().unwrap();
    let target = match change {
        Change::SaveNewest => newest.clone(),
        // Not the newest: only a row with rows under it changes the step.
        Change::SaveOlder | Change::SaveBelow => older,
        Change::Edit => own,
    };
    // The row watched: the newest, or one on screen while the newest is under the list.
    let watched = match change {
        Change::SaveBelow => shown_row(&rt),
        _ => newest.clone(),
    };
    let before = info(&rt, &watched).unwrap().rect[1];
    match change {
        Change::Edit => rt.state.send(Command::Edit {
            channel: CHANNEL.into(),
            ts: target.clone(),
            text: "Changed".into(),
        }),
        Change::SaveBelow => rt.state.send(Command::SaveMessage {
            channel: CHANNEL.into(),
            ts: target.clone(),
        }),
        _ => {
            hover(&mut rt, &target);
            let r = info(&rt, &format!("save-{target}")).unwrap().rect;
            let (x, y) = (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
            rt.pointer_move(x, y);
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
            rt.frame(1.0 / 60.0);
        }
    }
    slack_core::set_demo_hold(false);
    // The UI wakes once, with both answers in: core has them before the UI takes any.
    let deadline = Instant::now() + Duration::from_secs(20);
    let answered = |v: &ViewState| {
        let row = v.messages.iter().find(|m| m.ts == target);
        !v.bookmarks.is_empty()
            && row.is_some_and(|m| match change {
                Change::Edit => m.edited,
                _ => m.saved,
            })
    };
    while !rt.state.core_view().is_some_and(|v| answered(&v)) {
        assert!(Instant::now() < deadline, "the answers never came");
        std::thread::sleep(Duration::from_millis(10));
    }
    wake(&mut rt);
    let v = rt.state.view_state();
    assert!(!v.bookmarks.is_empty(), "the bar never landed");
    let row = v.messages.iter().find(|m| m.ts == target).unwrap();
    match change {
        Change::Edit => assert!(row.edited),
        _ => assert!(row.saved),
    }
    let ys: Vec<f32> = (0..30)
        .map(|_| {
            step(&mut rt, 1.0 / 60.0);
            info(&rt, &watched).map_or(f32::NAN, |e| e.rect[1])
        })
        .collect();
    let moved = ys.iter().any(|y| (y - before).abs() >= 0.5);
    let case = format!("{change:?} {from_end} from the end: {before} to {ys:?}");
    moved.then_some(case).into_iter().collect()
}

#[test]
fn a_save_or_edit_with_the_late_bar_keeps_the_newest_message_in_place() {
    let mut moved = Vec::new();
    for change in [Change::SaveNewest, Change::SaveOlder, Change::Edit] {
        for from_end in [5.0, 20.0, 30.0] {
            moved.extend(run(change, from_end));
        }
    }
    moved.extend(run(Change::SaveBelow, 600.0));
    assert!(moved.is_empty(), "{moved:#?}");
}
