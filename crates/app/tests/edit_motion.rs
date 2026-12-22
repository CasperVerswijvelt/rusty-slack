//! Opening and closing the edit box eases the row's height and keeps a bottom-pinned list pinned:
//! the whole edited row, reactions included, stays above the composer. Typing never animates the
//! height.

mod support;
use rune::{Key, Mods, Runtime};
use rusty_slack::ui::State;
use slack_core::{Doc, EmojiRef, ReactionRow};
use std::sync::Arc;
use support::{demo_state, info, launch, press, settle, step, type_text};

const OWN_TEXT: &str = "my words & more";

struct Rows {
    own: String,
    add: String,
}

/// The last row is yours, has a reaction, and the list is at its bottom.
fn runtime() -> (Runtime<State>, Rows) {
    runtime_at(|n| n - 1)
}

/// As [`runtime`] with the row `pick` chooses of the `n` shown as yours.
fn runtime_at(pick: fn(usize) -> usize) -> (Runtime<State>, Rows) {
    let mut state = demo_state();
    let mut own = String::new();
    state.edit_view(|v| {
        let n = v.messages.len();
        let m = Arc::make_mut(&mut v.messages[pick(n)]);
        m.is_own = true;
        m.edit_text = Some(OWN_TEXT.into());
        m.edit_doc = Some(Doc::from_mrkdwn(OWN_TEXT));
        m.reactions = vec![ReactionRow {
            emoji: EmojiRef {
                name: "+1".into(),
                unicode: Some("\u{1f44d}".into()),
                custom: None,
            },
            count: 2,
            mine: false,
        }];
        own = m.ts.clone();
        v.last_own_ts = Some(own.clone());
    });
    let mut rt = launch(state, true);
    settle(&mut rt);
    let add = format!("add-reaction-{own}");
    let rows = Rows { own, add };
    (rt, rows)
}

fn rect(rt: &Runtime<State>, k: &str) -> [f32; 4] {
    info(rt, k).unwrap_or_else(|| panic!("{k} not shown")).rect
}

/// The row's last visible part (its reaction row) ends above the composer.
fn clear_of_composer(rt: &Runtime<State>, rows: &Rows) {
    let c = rect(rt, "composer")[1];
    let r = rect(rt, &rows.add);
    assert!(
        r[1] + r[3] <= c + 0.5,
        "reaction row behind the composer: ends {} composer {c}",
        r[1] + r[3]
    );
    let row = rect(rt, &rows.own);
    assert!(
        row[1] >= rect(rt, "message-list")[1] - 0.5,
        "row top cut off"
    );
}

/// Plays frames after a change: the row's height passes strictly between `from` and `to`, the
/// reaction row never goes behind the composer, and the height ends on `to`.
fn plays(rt: &mut Runtime<State>, rows: &Rows, from: f32, to: f32) {
    let (lo, hi) = (from.min(to), from.max(to));
    let mut mid = false;
    for _ in 0..8 {
        step(rt, 0.03);
        let h = rect(rt, &rows.own)[3];
        mid |= h > lo + 0.5 && h < hi - 0.5;
        clear_of_composer(rt, rows);
    }
    assert!(mid, "the height passes between {from} and {to}");
    settle(rt);
    assert!((rect(rt, &rows.own)[3] - to).abs() < 0.5, "ends exact");
    clear_of_composer(rt, rows);
}

#[test]
fn a_row_out_of_sight_is_brought_into_view() {
    let (mut rt, rows) = runtime_at(|_| 1);
    let list = rect(&rt, "message-list");
    assert!(
        info(&rt, &rows.own).is_none_or(|e| e.rect[1] < list[1]),
        "the row starts out of sight"
    );
    press(&mut rt, Key::Up, Mods::NONE);
    settle(&mut rt);
    let row = rect(&rt, &rows.own);
    let composer = rect(&rt, "composer")[1];
    assert!(row[1] >= list[1] - 0.5, "top in view: {row:?} in {list:?}");
    assert!(row[1] + row[3] <= composer + 0.5, "end above the composer");
    // Typing a line keeps all of it in view.
    press(&mut rt, Key::Enter, Mods::SHIFT);
    type_text(&mut rt, "more");
    settle(&mut rt);
    let row = rect(&rt, &rows.own);
    assert!(
        row[1] + row[3] <= composer + 0.5,
        "still above the composer"
    );
}

#[test]
fn opening_and_closing_ease_the_height_and_keep_the_list_pinned() {
    let (mut rt, rows) = runtime();
    clear_of_composer(&rt, &rows);
    let h0 = rect(&rt, &rows.own)[3];
    press(&mut rt, Key::Up, Mods::NONE);
    clear_of_composer(&rt, &rows);
    // The target height: what a settled copy of the same state ends on.
    let mut probe = runtime();
    press(&mut probe.0, Key::Up, Mods::NONE);
    settle(&mut probe.0);
    let h1 = rect(&probe.0, &probe.1.own)[3];
    assert!(
        h1 > h0 + 20.0,
        "the box is taller than the text: {h1} vs {h0}"
    );
    plays(&mut rt, &rows, h0, h1);

    press(&mut rt, Key::Escape, Mods::NONE);
    plays(&mut rt, &rows, h1, h0);
}

#[test]
fn typing_a_line_grows_the_box_at_once_and_stays_pinned() {
    let (mut rt, rows) = runtime();
    press(&mut rt, Key::Up, Mods::NONE);
    settle(&mut rt);
    let h1 = rect(&rt, &rows.own)[3];
    press(&mut rt, Key::Enter, Mods::SHIFT);
    type_text(&mut rt, "second line");
    let after = rect(&rt, &rows.own)[3];
    clear_of_composer(&rt, &rows);
    settle(&mut rt);
    let end = rect(&rt, &rows.own)[3];
    assert!(end > h1 + 10.0, "a line was added: {end} vs {h1}");
    assert!(
        (after - end).abs() < 0.5,
        "no easing while typing: {after} then {end}"
    );
    clear_of_composer(&rt, &rows);
}
