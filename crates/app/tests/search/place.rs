//! Back from an opened result keeps the place in the results; a new search starts at the top.

use rune::{Key, Mods, Runtime};
use rusty_slack::ui::State;
use slack_core::SearchStatus;

use crate::support;
use support::{demo_runtime_keys, press, step, wait};

const FRAME: f64 = 1.0 / 60.0;

/// The result rows shown in the list, top first: key and top edge.
fn shown(rt: &Runtime<State>) -> Vec<(String, f32)> {
    let mut rows: Vec<_> = rt
        .elements()
        .into_iter()
        .filter(|e| !e.exiting && e.path.contains("/search-rows/") && e.visible[3] > 1.0)
        .filter_map(|e| {
            let key = e.key?;
            key.starts_with(['C', 'D', 'G']).then(|| (key, e.rect[1]))
        })
        .collect();
    rows.sort_by(|a, b| a.1.total_cmp(&b.1));
    rows
}

/// Whether the sidebar row keyed `id` says it is selected.
fn row_selected(rt: &Runtime<State>, id: &str) -> bool {
    (rt.accessibility_tree().nodes.iter())
        .find(|(_, n)| n.author_id() == Some(id))
        .expect("the sidebar row")
        .1
        .is_selected()
        == Some(true)
}

/// Cmd+G, "the", Enter, and the first page drawn.
fn search(rt: &mut Runtime<State>) {
    press(rt, Key::Command('g'), Mods::CMD);
    press(rt, Key::Command('a'), Mods::CMD);
    press(rt, Key::Text("the".into()), Mods::NONE);
    press(rt, Key::Enter, Mods::NONE);
    wait(rt, "results", |s| {
        s.view_state()
            .search
            .as_ref()
            .is_some_and(|v| v.current().status == SearchStatus::Done)
    });
    for _ in 0..30 {
        step(rt, FRAME);
    }
}

#[test]
fn back_keeps_the_place_in_search_results_and_a_new_search_starts_at_the_top() {
    let mut rt = demo_runtime_keys();
    search(&mut rt);
    let top = shown(&rt);
    rt.wheel(700.0, 400.0, -500.0);
    for _ in 0..60 {
        step(&mut rt, FRAME);
    }
    let left = shown(&rt);
    assert_ne!(left[0].0, top[0].0, "the list scrolled");

    rt.click(&left[1].0.clone());
    wait(&mut rt, "the result's conversation", |s| {
        s.view_state().search.is_none()
    });
    for _ in 0..30 {
        step(&mut rt, FRAME);
    }
    press(&mut rt, Key::Command('['), Mods::CMD);
    wait(&mut rt, "the results again", |s| {
        s.view_state().search.is_some()
    });
    // Every frame that draws the rows draws them where they were.
    for frame in 0..30 {
        let now = shown(&rt);
        if !now.is_empty() {
            assert_eq!(now[0], left[0], "frame {frame}");
        }
        step(&mut rt, FRAME);
    }
    assert!(!shown(&rt).is_empty());
    // The results cover the conversation: its sidebar row is not selected.
    let row = rt.state.view_state().selected.clone().unwrap();
    assert!(!row_selected(&rt, &row), "{row} under the results");

    // Closed and asked again: a new search, also with the same words.
    rt.click("search-close");
    wait(&mut rt, "the results closed", |s| {
        s.view_state().search.is_none()
    });
    search(&mut rt);
    assert_eq!(shown(&rt)[0], top[0], "a new search starts at the top");
}
