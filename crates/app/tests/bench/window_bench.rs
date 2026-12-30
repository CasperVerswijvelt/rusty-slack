//! What conversations in windows of their own cost: memory with one, two and four windows, and
//! instructions for typing and incoming events with a second one. All `#[ignore]`d.
//!
//! Run as `action_bench`, with `window_bench::` for the filter.

use rune::{App, AppSpec, Env, Key, KeyEvent, Mods, Runtime};
use rusty_slack::ui::{self, State};
use slack_core::{Command, WindowCommand};
use std::time::{Duration, Instant};

use crate::action_bench::{
    DESIGN, DT, FIRE, GENERAL, LINKS, Meter, open, quiet, sleep_until, view,
};
use crate::memory_bench::live;
use crate::picture_rig::{MB, usage};
use crate::support;

/// The app with its windows, wired as `main.rs` wires it, the main one in front.
fn windows_ready() -> Runtime<State> {
    let spec = AppSpec {
        on_key: Some(ui::on_key),
        poll: Some(ui::poll),
        fonts: rusty_slack::FONTS,
        families: ("Lato, Inter", "ui-monospace"),
        setup: Some(|s: &mut State, waker| s.setup(waker)),
        ..AppSpec::without_init("bench", (1200.0, 800.0), view)
    };
    let app = App::new(spec)
        .keep_running()
        .on_close_request(ui::on_close_request)
        .on_close(ui::on_close)
        .turn_scope_with_key(ui::enter_window, ui::leave_window);
    let handle = app.handle();
    let mut rt = app
        .init(move || State::demo(Some(handle), false, chrono_tz::Tz::UTC, None))
        .headless_runtime((1200.0, 800.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.window_focus(true);
    quiet(&mut rt);
    rt
}

/// Host frames for the main window and those `beside` it, until none had anything to draw.
fn all_quiet(rt: &mut Runtime<State>, beside: &[String]) {
    let start = Instant::now();
    let (mut still, mut n) = (0, 0);
    while (still < 15 || n < 40 || !rt.state.images_settled()) && n < 900 {
        let mut m = Meter::start(rt);
        let mut drew = m.frame(rt, DT);
        for key in beside {
            drew |= rt
                .with_window(key, |w| Meter::start(w).frame(w, DT))
                .expect("its window");
        }
        still = if drew { 0 } else { still + 1 };
        n += 1;
        sleep_until(start + Duration::from_secs_f64(f64::from(n) * DT));
    }
    assert!(n < 900, "did not settle");
}

/// Opens `id` in a window of its own, then gives the main one the front again.
fn open_beside(rt: &mut Runtime<State>, beside: &mut Vec<String>, id: &str) {
    rt.state
        .send(Command::Window(WindowCommand::Open(id.into())));
    beside.push(support::windows::opened(rt, id));
    rt.window_focus(true);
    all_quiet(rt, beside);
}

/// Footprint and live heap now. The kernel's count: the `footprint` tool waits for a permission
/// that a run without a user at the Mac never gets.
fn held(name: &str) {
    let footprint = usage().0 as f64 / MB;
    println!("{name}: footprint {footprint:.1} MB, live {:?}", live());
}

/// What one, two and four windows hold, and what closing the extra ones gives back.
#[test]
#[ignore]
fn memory_windows() {
    let mut rt = windows_ready();
    open(&mut rt, FIRE);
    held("one window, #firehose");
    // Again twice: what stays after a close must not grow.
    for round in 1..=3 {
        let mut beside = Vec::new();
        for (name, id) in [
            ("#general", GENERAL),
            ("#design", DESIGN),
            ("#links", LINKS),
        ] {
            open_beside(&mut rt, &mut beside, id);
            held(&format!("{name} beside, {} windows", beside.len() + 1));
        }
        for key in std::mem::take(&mut beside) {
            assert!(rt.request_close_window(&key));
        }
        quiet(&mut rt);
        assert!(rt.shared_window_keys().is_empty());
        held(&format!("extra windows closed ({round})"));
    }
}

/// Instructions of the whole process (core's threads too) for `what`.
fn instructions(name: &str, what: impl FnOnce()) {
    let from = usage().2;
    what();
    let spent = usage().2 - from;
    println!("{name}: {:.0} M instructions", spent as f64 / 1e6);
}

/// Typing in #firehose and the demo's five kinds of event, with `id` in a window beside it.
fn costs(id: Option<&str>) {
    let mut rt = windows_ready();
    open(&mut rt, FIRE);
    let mut beside = Vec::new();
    if let Some(id) = id {
        open_beside(&mut rt, &mut beside, id);
    }
    rt.click("composer-input");
    all_quiet(&mut rt, &beside);
    let text = "the quick brown fox jumps over the lazy dog and keeps running!";
    let commits = |rt: &mut Runtime<State>| {
        let of = |key: &String| rt.with_window(key, |w| w.stats.commits);
        beside.iter().filter_map(of).sum::<u64>()
    };
    let before = commits(&mut rt);
    instructions("typing 60 keys", || {
        for c in text.chars().take(60) {
            rt.key(KeyEvent {
                key: Key::Text(c.to_string()),
                mods: Mods::NONE,
            });
            all_frames(&mut rt, &beside);
            std::thread::sleep(Duration::from_millis(16));
        }
        all_quiet(&mut rt, &beside);
    });
    println!("commits beside while typing: {}", commits(&mut rt) - before);
    for kind in ["elsewhere", "message", "reaction", "edit", "thread reply"] {
        let before = commits(&mut rt);
        // Whether the event posted in the conversation beside, which is then right to rebuild.
        let newest = |rt: &Runtime<State>| {
            let conv = id.and_then(|id| rt.state.view_state().extra.get(id));
            conv.and_then(|c| c.messages.last().map(|m| m.ts.clone()))
        };
        let last = newest(&rt);
        instructions(&format!("one event, {kind}"), || {
            rt.state.demo_tick();
            all_quiet(&mut rt, &beside);
        });
        let posted = newest(&rt) != last;
        let built = commits(&mut rt) - before;
        println!("commits beside, {kind}: {built}, posted there: {posted}");
    }
}

/// One host frame for each window.
fn all_frames(rt: &mut Runtime<State>, beside: &[String]) {
    Meter::start(rt).frame(rt, DT);
    for key in beside {
        rt.with_window(key, |w| Meter::start(w).frame(w, DT))
            .expect("its window");
    }
}

#[test]
#[ignore]
fn costs_alone() {
    costs(None);
}

#[test]
#[ignore]
fn costs_beside() {
    costs(Some(GENERAL));
}
