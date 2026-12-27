//! What a user feels in a large workspace. `#[ignore]`d, numbers only. The demo's size comes from
//! the environment:
//!
//! `RUSTY_SLACK_DEMO_SIZE=joined=20000,users=50000,unread=1000,emoji=5000
//! RUSTY_SLACK_DEMO_CHANNELS=8000 cargo nextest run --release -p rusty-slack --test bench
//! size_bench:: --run-ignored only --no-capture -j1`
//!
//! A time is one input or core update and its frame, on this thread: CPU, and wall in brackets.
//! Painting and the GPU are not in it.

use rune::{Key, KeyEvent, Mods, PresentedOutcome, Runtime};
use rusty_slack::ui::State;
use slack_core::{SectionKind, ViewKind, ViewStatus};
use std::time::{Duration, Instant};

use crate::action_bench::{launch, ui_cpu};

const DT: f64 = 1.0 / 60.0;
const GENERAL: &str = "CDEMOGEN";
const CMD_SHIFT: Mods = Mods {
    shift: true,
    ..Mods::CMD
};

/// CPU and wall ms.
#[derive(Clone, Copy, Default)]
struct Ms(f64, f64);

fn timed(f: impl FnOnce()) -> Ms {
    let (c, w) = (ui_cpu(), Instant::now());
    f();
    Ms(ui_cpu() - c, w.elapsed().as_secs_f64() * 1000.0)
}

fn show(v: &[Ms]) -> String {
    let at = |p: f64, pick: fn(&Ms) -> f64| {
        let mut v: Vec<f64> = v.iter().map(pick).collect();
        v.sort_by(f64::total_cmp);
        v.get(((v.len() as f64 - 1.0) * p).round() as usize)
            .copied()
            .unwrap_or(0.0)
    };
    format!(
        "{} frames, median {:.1} [{:.1}] worst {:.1} [{:.1}] sum {:.1}",
        v.len(),
        at(0.5, |m| m.0),
        at(0.5, |m| m.1),
        at(1.0, |m| m.0),
        at(1.0, |m| m.1),
        v.iter().map(|m| m.0).sum::<f64>()
    )
}

/// One host frame with core's updates; its time when it drew anything.
fn frame(rt: &mut Runtime<State>, input: impl FnOnce(&mut Runtime<State>)) -> Option<Ms> {
    let commits = rt.stats.commits;
    let mut woken = false;
    let ms = timed(|| {
        input(rt);
        rt.drain_headless_handle_updates();
        woken = rt.needs_commit();
        rt.frame(DT);
        for id in rt.core_mut().take_after_presented() {
            rt.core_mut()
                .answer_after_presented(id, PresentedOutcome::Presented(None));
        }
    });
    (woken || rt.stats.commits > commits).then_some(ms)
}

/// `input`, then frames until `done` holds and nothing moved for half a second.
fn act(
    rt: &mut Runtime<State>,
    name: &str,
    input: impl FnOnce(&mut Runtime<State>),
    done: impl Fn(&Runtime<State>) -> bool,
) {
    let start = Instant::now();
    let mut work: Vec<Ms> = frame(rt, input).into_iter().collect();
    let mut ready = done(rt).then(|| start.elapsed());
    let mut moved = Instant::now();
    while moved.elapsed() < Duration::from_millis(500) || ready.is_none() {
        std::thread::sleep(Duration::from_millis(4));
        if let Some(ms) = frame(rt, |_| {}) {
            work.push(ms);
            moved = Instant::now();
        }
        if ready.is_none() && done(rt) {
            ready = Some(start.elapsed());
        }
        if start.elapsed() > Duration::from_secs(120) {
            println!("{name}: gave up after 120 s");
            break;
        }
    }
    println!(
        "{name}: ready after {:.0} ms wall | first {:.1} [{:.1}] | {}",
        ready.unwrap_or_default().as_secs_f64() * 1000.0,
        work.first().map_or(0.0, |m| m.0),
        work.first().map_or(0.0, |m| m.1),
        show(&work)
    );
}

fn quiet(rt: &mut Runtime<State>) {
    act(rt, "  (settle)", |_| {}, |rt| rt.state.images_settled());
}

fn press(key: Key, mods: Mods) -> impl FnOnce(&mut Runtime<State>) {
    move |rt| {
        rt.key(KeyEvent { key, mods });
    }
}

/// Each key of `text` with its frame.
fn type_keys(rt: &mut Runtime<State>, name: &str, text: &str) {
    let mut keys = Vec::new();
    for c in text.chars() {
        keys.extend(frame(rt, press(Key::Text(c.to_string()), Mods::NONE)));
        std::thread::sleep(Duration::from_millis(16));
        frame(rt, |_| {});
    }
    println!("{name}: {}", show(&keys));
}

fn scroll(rt: &mut Runtime<State>, name: &str, at: (f32, f32), dy: f32) {
    let mut frames = Vec::new();
    for _ in 0..40 {
        // A scroll draws without a commit, so every frame counts.
        frames.push(timed(|| {
            rt.wheel(at.0, at.1, dy);
            rt.drain_headless_handle_updates();
            rt.frame(DT);
        }));
        std::thread::sleep(Duration::from_millis(8));
    }
    println!("{name}: {}", show(&frames));
}

fn ready() -> Runtime<State> {
    let t = Instant::now();
    let mut rt = launch(false, (1200.0, 800.0));
    println!(
        "start: demo built in {:.0} ms",
        t.elapsed().as_secs_f64() * 1000.0
    );
    let first = timed(|| {
        rt.frame(0.0);
    });
    println!("start: first frame {:.1} [{:.1}]", first.0, first.1);
    quiet(&mut rt);
    let v = rt.state.view_state();
    println!(
        "sizes: {} sidebar rows",
        v.sections.iter().map(|s| s.rows.len()).sum::<usize>()
    );
    rt
}

fn redraw(rt: &mut Runtime<State>, name: &str) {
    let frames: Vec<Ms> = (0..7)
        .map(|_| {
            timed(|| {
                rt.invalidate();
                rt.frame(DT);
            })
        })
        .collect();
    println!("{name}: {}", show(&frames));
}

#[test]
#[ignore]
fn sidebar() {
    let mut rt = ready();
    redraw(&mut rt, "redraw of the whole view (any event)");
    scroll(&mut rt, "sidebar scroll down", (100.0, 400.0), -120.0);
    scroll(&mut rt, "sidebar scroll up", (100.0, 400.0), 120.0);
    for _ in 0..40 {
        rt.wheel(100.0, 400.0, 500.0);
    }
    quiet(&mut rt);
    for kind in ["elsewhere", "message", "reaction"] {
        let before = rt.state.view_state() as *const _ as usize;
        act(
            &mut rt,
            &format!("one event, {kind}"),
            |rt| rt.state.demo_tick(),
            move |rt| rt.state.view_state() as *const _ as usize != before,
        );
    }
    let section = |rt: &Runtime<State>| {
        let sections = &rt.state.view_state().sections;
        let s = sections.iter().find(|s| s.kind == SectionKind::Channels);
        let s = s.expect("the Channels section");
        (s.id.clone(), s.collapsed)
    };
    let header = format!("section-header-{}", section(&rt).0);
    for round in 1..=2 {
        for name in ["fold", "unfold"] {
            let was = section(&rt).1;
            act(
                &mut rt,
                &format!("{name} Channels ({round})"),
                |rt| rt.click(&header),
                |rt| section(rt).1 != was,
            );
        }
    }
}

#[test]
#[ignore]
fn dialogs() {
    let mut rt = ready();
    for round in 1..=2 {
        act(
            &mut rt,
            &format!("Cmd+K open ({round})"),
            press(Key::Command('k'), Mods::CMD),
            |_| true,
        );
        type_keys(&mut rt, "Cmd+K key", "project");
        act(
            &mut rt,
            "Cmd+K close",
            press(Key::Escape, Mods::NONE),
            |_| true,
        );
    }
    for round in 1..=2 {
        act(
            &mut rt,
            &format!("channel browser open ({round})"),
            press(Key::Command('l'), CMD_SHIFT),
            |rt| {
                let b = rt.state.view_state().browser.as_ref();
                b.is_some_and(|b| !b.loading && !b.rows.is_empty())
            },
        );
        let b = rt.state.view_state().browser.as_ref();
        println!("  browser lists {}", b.map_or(0, |b| b.rows.len()));
        type_keys(&mut rt, "browser key", "proj");
        scroll(&mut rt, "browser scroll", (600.0, 450.0), -120.0);
        act(
            &mut rt,
            "channel browser close",
            press(Key::Escape, Mods::NONE),
            |rt| rt.state.view_state().browser.is_none(),
        );
    }
    act(
        &mut rt,
        "open #general",
        |rt| rt.state.open_channel(GENERAL),
        |rt| rt.state.view_state().selected.as_deref() == Some(GENERAL),
    );
    quiet(&mut rt);
    for round in 1..=2 {
        act(
            &mut rt,
            &format!("emoji picker open ({round})"),
            |rt| rt.click("composer-emoji"),
            |rt| rt.state.images_settled(),
        );
        type_keys(&mut rt, "emoji search key", "team");
        act(
            &mut rt,
            "emoji picker close",
            press(Key::Escape, Mods::NONE),
            |_| true,
        );
    }
    for text in ["#proj", ":team", "@person"] {
        rt.click("composer-input");
        quiet(&mut rt);
        type_keys(&mut rt, &format!("composer key, {text}"), text);
        for _ in 0..text.len() + 1 {
            frame(&mut rt, press(Key::Backspace, Mods::NONE));
        }
        frame(&mut rt, press(Key::Escape, Mods::NONE));
        quiet(&mut rt);
    }
    let unreads = |rt: &Runtime<State>| {
        rt.state.view_state().view.as_ref().is_some_and(|d| {
            d.kind == ViewKind::Unreads
                && !d.unreads().is_empty()
                && d.unreads().iter().all(|g| g.state == ViewStatus::Ready)
        })
    };
    act(
        &mut rt,
        "open Unreads",
        press(Key::Command('a'), CMD_SHIFT),
        unreads,
    );
    scroll(&mut rt, "Unreads scroll", (700.0, 400.0), -120.0);
}

#[test]
#[ignore]
fn heavy_messages() {
    let mut rt = ready();
    for (name, id) in [
        ("40,000 characters", "CSIZELONG"),
        ("40,000 characters, one word", "CSIZEWORD"),
        ("5,000 line code block", "CSIZECODE"),
        ("50 reactions", "CSIZEREACT"),
    ] {
        act(
            &mut rt,
            "open #general",
            |rt| rt.state.open_channel(GENERAL),
            |rt| rt.state.view_state().selected.as_deref() == Some(GENERAL),
        );
        quiet(&mut rt);
        act(
            &mut rt,
            &format!("open channel, {name}"),
            |rt| rt.state.open_channel(id),
            |rt| {
                let v = rt.state.view_state();
                v.selected.as_deref() == Some(id) && v.messages.len() > 1
            },
        );
        scroll(&mut rt, &format!("scroll, {name}"), (700.0, 400.0), 120.0);
        redraw(&mut rt, &format!("redraw, {name}"));
    }
}
