//! A popover never runs past the window: the Recent list, opened over a long history in a short
//! window, ends inside it (its own list scrolls). Headless, on demo data.

use crate::support;
use rune::{Env, Key, Mods, Runtime};
use rusty_slack::ui::theme::z;
use rusty_slack::ui::{self, State};
use support::title_bar::{BUTTONS, set_insets, sized};
use support::{demo_state, has_key, hover, info, press, settle, type_text, wait};

const HEIGHT: f32 = 600.0;
/// The gap every popover keeps to the window edge.
const EDGE: f32 = 8.0;

#[test]
fn the_recent_popover_ends_inside_a_short_window() {
    // The history is built in a tall window, where the whole sidebar is clickable.
    let mut rt: Runtime<State> = Runtime::new(
        demo_state(),
        ui::view,
        (1200.0, 1600.0),
        Env::new(true, 1.0),
    );
    rt.frame(0.0);
    rt.frame(1.0 / 60.0);
    let ids: Vec<String> = rt
        .state
        .view_state()
        .sections
        .iter()
        .flat_map(|s| s.rows.iter().map(|r| r.id.clone()))
        .collect();
    let mut visited = 0;
    for id in ids {
        if !has_key(&rt, &id) {
            continue;
        }
        rt.click(&id);
        wait(&mut rt, "the channel", |s| {
            s.view_state().selected.as_deref() == Some(id.as_str())
        });
        visited += 1;
    }
    assert!(visited >= 14, "the demo has too few channels: {visited}");
    let mut rt = Runtime::new(rt.state, ui::view, (1200.0, HEIGHT), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(1.0 / 60.0);
    rt.click("nav-recent");
    settle(&mut rt);
    let menu = info(&rt, "nav-recent-menu")
        .expect("the Recent popover is open")
        .rect;
    let list = info(&rt, "nav-recent-list").expect("the list").rect;
    assert!(
        list[3] < visited as f32 * 40.0,
        "the history does not overflow: list {list:?}"
    );
    for (what, r) in [("popover", menu), ("its list", list)] {
        let bottom = r[1] + r[3];
        assert!(
            bottom <= HEIGHT - EDGE + 0.5,
            "the {what} ends at {bottom}, past the window ({HEIGHT}) less its edge gap: {r:?}"
        );
    }
}

/// The emoji picker has a fixed height: in a window shorter than it, it shrinks and stays whole
/// inside the window.
#[test]
fn the_emoji_picker_shrinks_in_a_short_window() {
    const SHORT: f32 = 360.0;
    let mut rt: Runtime<State> =
        Runtime::new(demo_state(), ui::view, (1200.0, SHORT), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(1.0 / 60.0);
    rt.click("composer-emoji");
    settle(&mut rt);
    let r = info(&rt, "emoji-picker").expect("the picker is open").rect;
    assert!(
        r[3] < ui::theme::PICKER_H,
        "the picker did not shrink: {r:?}"
    );
    assert!(
        r[1] >= EDGE - 0.5 && r[1] + r[3] <= SHORT - EDGE + 0.5,
        "the picker {r:?} is not inside the {SHORT} px window less its edge gap"
    );
    let grid = info(&rt, "emoji-grid").expect("the grid").rect;
    assert!(grid[1] + grid[3] <= SHORT - EDGE + 0.5, "grid {grid:?}");
}

/// In a window too low for the picker it takes the window's height, over what it was opened
/// from: the room beside the composer's button or a message's is far less.
#[test]
fn the_emoji_picker_fills_a_low_window() {
    const SIZE: (f32, f32) = (640.0, 420.0);
    // With window buttons on the view it stays under their title bar.
    for (from_message, buttons) in [(false, false), (true, false), (false, true)] {
        let mut rt = if buttons {
            windows(SIZE)
        } else {
            Runtime::new(demo_state(), ui::view, SIZE, Env::new(true, 1.0))
        };
        rt.frame(0.0);
        rt.frame(1.0 / 60.0);
        settle(&mut rt);
        let top = if buttons { z(32.0) + EDGE } else { EDGE };
        let button = if from_message {
            let ts = (rt.state.view_state().messages.iter().rev())
                .map(|m| m.ts.clone())
                .find(|ts| {
                    info(&rt, ts).is_some_and(|e| e.rect[1] > 100.0 && e.rect[1] < SIZE.1 - 200.0)
                })
                .expect("a message in sight");
            hover(&mut rt, &ts);
            settle(&mut rt);
            format!("react-{ts}")
        } else {
            "composer-emoji".to_string()
        };
        rt.click(&button);
        settle(&mut rt);
        let r = info(&rt, "emoji-picker").expect("the picker is open").rect;
        assert!(
            (r[1] - top).abs() < 0.5 && (r[1] + r[3] - (SIZE.1 - EDGE)).abs() < 0.5,
            "from {button}: the picker {r:?} does not span the window"
        );
    }
}

/// The row `key`, selected with the keys, shows whole inside `list`, which ends inside the window.
fn assert_row_shown(rt: &Runtime<State>, list: &str, key: &str, height: f32) {
    let l = info(rt, list).expect("the list").visible;
    let row = info(rt, key).expect("the selected row");
    let (r, v) = (row.rect, row.visible);
    assert!(
        l[1] + l[3] <= height - EDGE + 0.5,
        "the list {l:?} runs out"
    );
    assert!(
        v[3] >= r[3] - 0.5 && r[1] >= l[1] - 0.5 && r[1] + r[3] <= l[1] + l[3] + 0.5,
        "{key} {r:?} (visible {v:?}) is not inside the list {l:?}"
    );
}

/// A Windows window of `size` with its caption buttons.
fn windows(size: (f32, f32)) -> Runtime<State> {
    let mut rt = sized("windows", 100, size);
    set_insets(&mut rt, 0.0, BUTTONS);
    wait(&mut rt, "sections", |s| s.view_state().sections_editable);
    rt
}

/// Up from the first row picks the last: it is scrolled into the capped list.
fn last_suggestion_shows(rt: &mut Runtime<State>, height: f32) {
    let count = rt.state.autocomplete_list().expect("a list").rows().len();
    press(rt, Key::Up, Mods::NONE);
    settle(rt);
    let row = format!("ac-row-{}", count - 1);
    assert_row_shown(rt, "autocomplete-list", &row, height);
    // Only the list gives way.
    let help = info(rt, "autocomplete-help")
        .expect("the key hints")
        .visible;
    assert!(help[3] >= 31.5, "squashed: {help:?}");
}

#[test]
fn the_last_command_scrolls_into_the_capped_suggestions() {
    let mut rt = windows((640.0, 387.5));
    type_text(&mut rt, "/");
    settle(&mut rt);
    last_suggestion_shows(&mut rt, 387.5);
}

#[test]
fn the_last_person_scrolls_into_the_suggestions_over_a_tall_draft() {
    let mut rt = windows((732.0, 540.0));
    for _ in 0..5 {
        type_text(&mut rt, "a");
        press(&mut rt, Key::Enter, Mods::SHIFT);
    }
    type_text(&mut rt, "@");
    settle(&mut rt);
    last_suggestion_shows(&mut rt, 540.0);
}

#[test]
fn the_last_person_scrolls_into_the_capped_new_message_list() {
    let mut rt = windows((640.0, 387.5));
    press(&mut rt, Key::Command('n'), support::primary());
    type_text(&mut rt, "a");
    wait(&mut rt, "the people", |s| s.view_state().people_for == "a");
    settle(&mut rt);
    let people = &rt.state.view_state().people;
    let last = format!("new-person-{}", people.last().expect("people").id);
    assert!(people.len() >= 5, "too few people: {}", people.len());
    press(&mut rt, Key::Up, Mods::NONE);
    settle(&mut rt);
    assert_row_shown(&rt, "new-message-dropdown", &last, 387.5);
}

/// The New message list for "a", scrolled to its last person with Up.
fn people_scrolled_to_the_end() -> Runtime<State> {
    let mut rt = windows((640.0, 387.5));
    press(&mut rt, Key::Command('n'), support::primary());
    type_text(&mut rt, "a");
    wait(&mut rt, "the people", |s| s.view_state().people_for == "a");
    press(&mut rt, Key::Up, Mods::NONE);
    settle(&mut rt);
    rt
}

/// The first person, the one Enter adds, shows in a list that still scrolls. A space changes the
/// query and keeps all its matches.
fn assert_first_person_shows(rt: &Runtime<State>) {
    let people = &rt.state.view_state().people;
    assert!(people.len() >= 5, "too few people: {}", people.len());
    let first = format!("new-person-{}", people[0].id);
    assert_row_shown(rt, "new-message-dropdown", &first, 387.5);
}

#[test]
fn typing_brings_the_first_person_back_into_the_new_message_list() {
    let mut rt = people_scrolled_to_the_end();
    type_text(&mut rt, " ");
    settle(&mut rt);
    assert_eq!(rt.state.view_state().people_for, "a ");
    assert_first_person_shows(&rt);
}

#[test]
fn an_answer_brings_the_first_person_into_a_wheeled_new_message_list() {
    let mut rt = people_scrolled_to_the_end();
    type_text(&mut rt, " ");
    // Wheeled over the old rows, before core answers.
    let list = info(&rt, "new-message-dropdown").expect("the list").visible;
    rt.wheel(list[0] + list[2] / 2.0, list[1] + list[3] / 2.0, -10_000.0);
    rt.frame(1.0 / 60.0);
    // Not `wait`: it takes the view outside the app's wake-up.
    settle(&mut rt);
    assert_eq!(rt.state.view_state().people_for, "a ");
    assert_first_person_shows(&rt);
}
