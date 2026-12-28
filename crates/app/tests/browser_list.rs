//! The channel browser with thousands of channels: only the rows in view are built (#109).

mod support;

use rune::{Key, Mods, Runtime};
use rusty_slack::ui::State;
use slack_core::BrowseSort;
use std::sync::Once;
use std::time::Instant;
use support::*;

/// Fewer than the 3,000 one load reads, so the whole list is there.
const EXTRA: usize = 2500;
const DT: f64 = 1.0 / 60.0;

/// A demo runtime whose team has [`EXTRA`] more channels.
fn big_runtime() -> Runtime<State> {
    static ENV: Once = Once::new();
    // SAFETY: every test of this binary passes here before it starts a thread that reads the
    // environment, and `Once` holds the others back until the variable is set.
    ENV.call_once(|| unsafe {
        std::env::set_var("RUSTY_SLACK_DEMO_CHANNELS", EXTRA.to_string());
    });
    demo_runtime()
}

fn open_browser(rt: &mut Runtime<State>) {
    press(
        rt,
        Key::Command('l'),
        Mods {
            shift: true,
            ..Mods::CMD
        },
    );
    wait(rt, "the browser rows", |s| {
        s.view_state()
            .browser
            .as_ref()
            .is_some_and(|b| !b.loading && !b.rows.is_empty())
    });
}

fn ids(rt: &Runtime<State>) -> Vec<String> {
    let browser = rt.state.view_state().browser.as_ref().unwrap();
    browser.rows.iter().map(|r| r.id.clone()).collect()
}

/// How many channel rows exist as elements.
fn built(rt: &Runtime<State>) -> usize {
    rt.elements()
        .into_iter()
        .filter_map(|e| e.key)
        .filter(|k| k.starts_with("browse-C"))
        .count()
}

/// The row of channel `id` is wholly inside the list.
fn in_view(rt: &Runtime<State>, id: &str) -> bool {
    let list = info(rt, "browser-list").expect("list").rect;
    info(rt, &format!("browse-{id}")).is_some_and(|r| {
        r.rect[1] >= list[1] - 0.5 && r.rect[1] + r.rect[3] <= list[1] + list[3] + 0.5
    })
}

#[test]
fn browser_builds_only_the_rows_near_the_view() {
    let mut rt = big_runtime();
    open_browser(&mut rt);
    assert!(ids(&rt).len() > EXTRA);
    let n = built(&rt);
    assert!((1..80).contains(&n), "{n} rows built of {}", ids(&rt).len());
}

#[test]
fn browser_selection_far_down_scrolls_into_view() {
    let mut rt = big_runtime();
    open_browser(&mut rt);
    let ids = ids(&rt);
    // Up from the first row wraps to the last one.
    press(&mut rt, Key::Up, Mods::NONE);
    settle(&mut rt);
    let last = ids.last().unwrap();
    assert!(in_view(&rt, last), "the last row shows");
    assert!(built(&rt) < 80, "{} rows built", built(&rt));
    press(&mut rt, Key::Down, Mods::NONE);
    settle(&mut rt);
    assert!(in_view(&rt, &ids[0]), "back at the first row");
}

#[test]
fn browser_query_scrolls_back_to_the_top() {
    let mut rt = big_runtime();
    open_browser(&mut rt);
    press(&mut rt, Key::Up, Mods::NONE);
    settle(&mut rt);
    type_text(&mut rt, "p");
    wait(&mut rt, "the filter", |s| {
        s.view_state()
            .browser
            .as_ref()
            .is_some_and(|b| b.query == "p")
    });
    let first = ids(&rt)[0].clone();
    assert!(in_view(&rt, &first), "the first match shows");
    // Back to all channels: the rows that come in above the first match show too.
    press(&mut rt, Key::Backspace, Mods::NONE);
    wait(&mut rt, "no filter", |s| {
        s.view_state()
            .browser
            .as_ref()
            .is_some_and(|b| b.query.is_empty())
    });
    let first = ids(&rt)[0].clone();
    assert!(in_view(&rt, &first), "the first row shows again");
}

/// Choosing a sort in its menu reorders the list and scrolls it back to the top.
#[test]
fn browser_sort_choice_reorders_and_scrolls_to_the_top() {
    let mut rt = big_runtime();
    open_browser(&mut rt);
    press(&mut rt, Key::Up, Mods::NONE);
    settle(&mut rt);
    let was = ids(&rt);
    rt.click("browser-sort");
    rt.frame(DT);
    // "Z to A".
    rt.click("browser-sort-1");
    wait(&mut rt, "the new order", |s| {
        s.view_state()
            .browser
            .as_ref()
            .is_some_and(|b| b.choices.sort == BrowseSort::NameDesc)
    });
    let now = ids(&rt);
    assert_eq!(now.first(), was.last());
    assert!(in_view(&rt, &now[0]), "the first row shows");
}

/// The channels `RUSTY_SLACK_DEMO_CHANNELS` adds can be joined like the others.
#[test]
fn browser_joins_an_added_channel() {
    const ID: &str = "CDEMOX00003";
    let mut rt = big_runtime();
    open_browser(&mut rt);
    type_text(&mut rt, "project-00003");
    wait(&mut rt, "the match", |s| {
        s.view_state()
            .browser
            .as_ref()
            .is_some_and(|b| b.rows.len() == 1)
    });
    hover(&mut rt, &format!("browse-{ID}"));
    rt.click(&format!("browse-join-{ID}"));
    wait(&mut rt, "the joined channel", |s| {
        s.view_state().selected.as_deref() == Some(ID) && s.view_state().browser.is_none()
    });
    // Listed once, as joined.
    open_browser(&mut rt);
    let rows = &rt.state.view_state().browser.as_ref().unwrap().rows;
    let found: Vec<bool> = rows
        .iter()
        .filter(|r| r.id == ID)
        .map(|r| r.joined)
        .collect();
    assert_eq!(found, [true]);
}

/// Wait for core, then time the UI frames that show its answer.
fn timed(rt: &mut Runtime<State>, done: impl Fn(&State) -> bool) -> (f64, f64) {
    wait_state(&mut rt.state, "core", done);
    rt.invalidate();
    let t = Instant::now();
    rt.frame(DT);
    let first = t.elapsed().as_secs_f64() * 1000.0;
    let worst = (0..30).fold(first, |worst, _| {
        let t = Instant::now();
        rt.frame(DT);
        worst.max(t.elapsed().as_secs_f64() * 1000.0)
    });
    (first, worst)
}

/// Timing, for humans:
/// `cargo nextest run --release -p rusty-slack --test browser_list --run-ignored only --no-capture`
#[test]
#[ignore]
fn browser_timing() {
    let mut rt = big_runtime();
    for run in 0..4 {
        let t = Instant::now();
        rt.key(rune::KeyEvent {
            key: Key::Command('l'),
            mods: Mods {
                shift: true,
                ..Mods::CMD
            },
        });
        rt.frame(DT);
        let key = t.elapsed().as_secs_f64() * 1000.0;
        let (open, open_worst) = timed(&mut rt, |s| {
            s.view_state()
                .browser
                .as_ref()
                .is_some_and(|b| !b.loading && !b.rows.is_empty())
        });
        let t = Instant::now();
        rt.key(rune::KeyEvent {
            key: Key::Text("p".into()),
            mods: Mods::NONE,
        });
        rt.frame(DT);
        let typed_key = t.elapsed().as_secs_f64() * 1000.0;
        let (typed, typed_worst) = timed(&mut rt, |s| {
            s.view_state()
                .browser
                .as_ref()
                .is_some_and(|b| b.query == "p")
        });
        println!(
            "run {run}: open: key frame {key:.1} ms, rows frame {open:.1} ms, worst {open_worst:.1} ms | letter: key frame {typed_key:.1} ms, rows frame {typed:.1} ms, worst {typed_worst:.1} ms"
        );
        press(&mut rt, Key::Escape, Mods::NONE);
        settle(&mut rt);
    }
}
