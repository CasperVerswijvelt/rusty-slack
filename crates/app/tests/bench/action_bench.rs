//! Headless benchmark of single actions on demo data: what one switch, key, event or idle
//! minute costs. All `#[ignore]`d: numbers for humans, not the gate.
//!
//! Run (one at a time, so the tests do not slow each other):
//! `cargo nextest run --release -p rusty-slack --test bench action_bench:: --run-ignored only --no-capture -j1`
//!
//! The runtime is wired as `main.rs` wires it (`App::headless_runtime`): core wakes the UI
//! through the `AppHandle`, and [`Meter::frame`] drains those updates and draws one frame, at
//! 60 Hz of real time. Painting and the GPU are not in it.
//!
//! In the output, `work` frames are those that took a core update or committed a view. `ui` is
//! this thread's CPU time, `proc` the whole process's (core and decoder threads included).

use rune::{App, AppSpec, Env, Key, KeyEvent, Mods, PresentedOutcome, Runtime};
use rusty_slack::ui::{self, State};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use crate::memory_bench::{footprint, gauges, live};

pub(crate) const DT: f64 = 1.0 / 60.0;
pub(crate) const FIRE: &str = "CDEMOFIRE";
pub(crate) const DESIGN: &str = "CDEMODSN";
pub(crate) const GENERAL: &str = "CDEMOGEN";
pub(crate) const LINKS: &str = "CDEMOLNK";

static VIEWS: AtomicU64 = AtomicU64::new(0);

/// `ui::view`, counted.
pub(crate) fn view(s: &State, cx: &mut rune::Cx<State>) -> rune::El {
    VIEWS.fetch_add(1, Ordering::Relaxed);
    ui::view(s, cx)
}

#[repr(C)]
struct Timespec {
    sec: i64,
    nsec: i64,
}

unsafe extern "C" {
    fn clock_gettime(id: i32, ts: *mut Timespec) -> i32;
}

fn cpu_ms(clock: i32) -> f64 {
    let mut t = Timespec { sec: 0, nsec: 0 };
    unsafe { clock_gettime(clock, &mut t) };
    t.sec as f64 * 1000.0 + t.nsec as f64 / 1e6
}

pub(crate) fn ui_cpu() -> f64 {
    cpu_ms(if cfg!(target_os = "macos") { 16 } else { 3 })
}

pub(crate) fn proc_cpu() -> f64 {
    cpu_ms(if cfg!(target_os = "macos") { 12 } else { 2 })
}

pub(crate) fn launch(live: bool, size: (f32, f32)) -> Runtime<State> {
    let spec = AppSpec {
        on_key: Some(ui::on_key),
        poll: Some(ui::poll),
        fonts: rusty_slack::FONTS,
        families: ("Lato, Inter", "ui-monospace"),
        setup: Some(|s: &mut State, waker| s.setup(waker)),
        ..AppSpec::without_init("bench", size, view)
    };
    let app = App::new(spec);
    let handle = app.handle();
    app.init(move || State::demo(Some(handle), live, chrono_tz::Tz::UTC, None))
        .headless_runtime(size, Env::new(true, 1.0))
}

pub(crate) fn pct(v: &[f64], p: f64) -> f64 {
    let mut v = v.to_vec();
    v.sort_by(f64::total_cmp);
    v.get(((v.len() as f64 - 1.0) * p) as usize)
        .copied()
        .unwrap_or(0.0)
}

/// The runtime's counters: commits, rebuilds, relayouts, remounts.
fn counts(rt: &Runtime<State>) -> [u64; 4] {
    let s = rt.stats;
    [s.commits, s.rebuilds, s.relayouts, s.remounts]
}

pub(crate) struct Meter {
    counts: [u64; 4],
    views: u64,
    wall: Instant,
    ui0: f64,
    proc0: f64,
    frames: u32,
    /// Frame times of work frames: draining core's updates plus the frame.
    work: Vec<f64>,
    /// The part of a work frame spent in `State::wake_refresh`.
    drain: Vec<f64>,
    /// From the start to the end of the first frame that committed.
    first_commit: Option<f64>,
}

impl Meter {
    pub(crate) fn start(rt: &Runtime<State>) -> Meter {
        Meter {
            counts: counts(rt),
            views: VIEWS.load(Ordering::Relaxed),
            wall: Instant::now(),
            ui0: ui_cpu(),
            proc0: proc_cpu(),
            frames: 0,
            work: Vec::new(),
            drain: Vec::new(),
            first_commit: None,
        }
    }

    /// `input` and then one host frame, timed as one. True when it did any work.
    fn step(
        &mut self,
        rt: &mut Runtime<State>,
        dt: f64,
        input: impl FnOnce(&mut Runtime<State>),
    ) -> bool {
        let commits = rt.stats.commits;
        let t = Instant::now();
        input(rt);
        let d = Instant::now();
        rt.drain_headless_handle_updates();
        let drained = d.elapsed().as_secs_f64() * 1000.0;
        // An update from core (or the input just given) left the view to rebuild.
        let woken = rt.needs_commit();
        rt.frame(dt);
        for id in rt.core_mut().take_after_presented() {
            rt.core_mut()
                .answer_after_presented(id, PresentedOutcome::Presented(None));
        }
        let ms = t.elapsed().as_secs_f64() * 1000.0;
        self.frames += 1;
        let committed = rt.stats.commits > commits;
        if committed && self.first_commit.is_none() {
            self.first_commit = Some(self.wall.elapsed().as_secs_f64() * 1000.0);
        }
        if woken {
            self.drain.push(drained);
        }
        if woken || committed {
            self.work.push(ms);
        }
        woken || committed
    }

    pub(crate) fn frame(&mut self, rt: &mut Runtime<State>, dt: f64) -> bool {
        self.step(rt, dt, |_| {})
    }

    /// Host frames every 16 ms until nothing happened for `quiet` frames and every image is in.
    fn settle(&mut self, rt: &mut Runtime<State>, quiet: u32) {
        let start = Instant::now();
        let mut still = 0;
        let mut n = 0;
        while (still < quiet || n < 40 || !rt.state.images_settled()) && n < 900 {
            if self.frame(rt, DT) {
                still = 0;
            } else {
                still += 1;
            }
            n += 1;
            sleep_until(start + Duration::from_secs_f64(f64::from(n) * DT));
        }
        assert!(n < 900, "did not settle");
    }

    fn report(&self, rt: &Runtime<State>, name: &str) {
        let s = rt.stats;
        let [commits, rebuilds, relayouts, remounts] = counts(rt);
        let b = self.counts;
        println!(
            "{name}: {} frames, {} work: median {:.2} p99 {:.2} worst {:.2} ms; update {} max {:.2} sum {:.2} ms; first commit {:.1} ms | commits {} rebuilds {} relayouts {} remounts {} views {} | ui {:.1} ms proc {:.1} ms | elements {} nodes {}/{}",
            self.frames,
            self.work.len(),
            pct(&self.work, 0.5),
            pct(&self.work, 0.99),
            pct(&self.work, 1.0),
            self.drain.len(),
            pct(&self.drain, 1.0),
            self.drain.iter().sum::<f64>(),
            self.first_commit.unwrap_or(0.0),
            commits - b[0],
            rebuilds - b[1],
            relayouts - b[2],
            remounts - b[3],
            VIEWS.load(Ordering::Relaxed) - self.views,
            ui_cpu() - self.ui0,
            proc_cpu() - self.proc0,
            rt.elements().len(),
            s.layout_nodes,
            s.layout_total_nodes,
        );
    }
}

/// Sleeps in slices: macOS stretches one 16 ms sleep of a background process to 100 ms and
/// more, which then reads as a slow first commit.
pub(crate) fn sleep_until(due: Instant) {
    while Instant::now() < due {
        let left = due.saturating_duration_since(Instant::now());
        std::thread::sleep(left.min(Duration::from_millis(1)));
    }
}

/// `input`, then frames until the app is quiet, printed as `name`.
fn measure(rt: &mut Runtime<State>, name: &str, input: impl FnOnce(&mut Runtime<State>)) {
    let mut m = Meter::start(rt);
    m.step(rt, 0.0, input);
    m.settle(rt, 15);
    m.report(rt, name);
}

pub(crate) fn quiet(rt: &mut Runtime<State>) {
    Meter::start(rt).settle(rt, 30);
}

fn selected(rt: &Runtime<State>) -> String {
    rt.state.view_state().selected.clone().unwrap_or_default()
}

/// The demo past its first sync, at `size`.
fn ready(live: bool, size: (f32, f32)) -> Runtime<State> {
    let mut rt = launch(live, size);
    rt.frame(0.0);
    quiet(&mut rt);
    rt
}

pub(crate) fn open(rt: &mut Runtime<State>, id: &str) {
    rt.state.open_channel(id);
    quiet(rt);
    assert_eq!(selected(rt), id);
}

fn key(key: Key, mods: Mods) -> impl FnOnce(&mut Runtime<State>) {
    move |rt| {
        rt.key(KeyEvent { key, mods });
    }
}

/// Types `text` one key at a time, a frame after each and one more before the next.
fn type_keys(rt: &mut Runtime<State>, name: &str, text: &str) {
    let mut m = Meter::start(rt);
    let mut keys = Vec::new();
    for c in text.chars() {
        let t = Instant::now();
        m.step(rt, DT, key(Key::Text(c.to_string()), Mods::NONE));
        keys.push(t.elapsed().as_secs_f64() * 1000.0);
        std::thread::sleep(Duration::from_millis(16));
        m.frame(rt, DT);
    }
    println!(
        "{name}: {} keys, per key median {:.2} p99 {:.2} worst {:.2} ms",
        keys.len(),
        pct(&keys, 0.5),
        pct(&keys, 0.99),
        pct(&keys, 1.0)
    );
    m.report(rt, name);
}

/// What runs before the first frame and until the demo's content is up.
#[test]
#[ignore]
fn start() {
    let (t, c) = (Instant::now(), proc_cpu());
    let mut rt = launch(false, (1200.0, 800.0));
    let init = t.elapsed();
    let m_views = VIEWS.load(Ordering::Relaxed);
    rt.frame(0.0);
    let first = t.elapsed();
    let rows = rt.state.view_state().messages.len();
    let mut m = Meter::start(&rt);
    m.settle(&mut rt, 15);
    println!(
        "start: State::demo {:.1} ms, first frame done at {:.1} ms ({rows} rows), content at +{:.1} ms, {:.1} proc ms, {m_views} views before the frame",
        init.as_secs_f64() * 1000.0,
        first.as_secs_f64() * 1000.0,
        m.first_commit.unwrap_or(0.0),
        proc_cpu() - c,
    );
    m.report(&rt, "start, after the first frame");
}

#[test]
#[ignore]
fn switching() {
    let mut rt = ready(false, (1200.0, 800.0));
    open(&mut rt, GENERAL);
    measure(&mut rt, "switch to #firehose (first)", |rt| {
        rt.state.open_channel(FIRE)
    });
    for i in 1..=4 {
        measure(&mut rt, "switch to #general", |rt| {
            rt.state.open_channel(GENERAL)
        });
        measure(&mut rt, &format!("switch to #firehose ({i})"), |rt| {
            rt.state.open_channel(FIRE)
        });
    }
    measure(&mut rt, "switch to #design (first)", |rt| {
        rt.state.open_channel(DESIGN)
    });
    measure(&mut rt, "switch to #firehose (from #design)", |rt| {
        rt.state.open_channel(FIRE)
    });
    // #firehose has no thread in the demo: the one with most replies in #general.
    open(&mut rt, GENERAL);
    let messages = &rt.state.view_state().messages;
    let root = messages.iter().max_by_key(|m| m.reply_count);
    let (ts, replies) = root.map(|m| (m.ts.clone(), m.reply_count)).unwrap();
    assert!(replies > 0, "a thread in #general");
    let at = ts.clone();
    rt.update(|_, tx| tx.scroll_into_view(at));
    quiet(&mut rt);
    let link = format!("replies-{ts}");
    measure(&mut rt, &format!("open thread ({replies} replies)"), |rt| {
        rt.click(&link)
    });
    assert!(rt.state.view_state().thread.is_some());
    measure(&mut rt, "close thread", |rt| rt.click("thread-close"));
}

#[test]
#[ignore]
fn panels() {
    let mut rt = ready(false, (1200.0, 800.0));
    open(&mut rt, FIRE);
    for i in 1..=2 {
        measure(
            &mut rt,
            &format!("search open ({i})"),
            key(Key::Command('g'), Mods::CMD),
        );
        type_keys(&mut rt, "search typing", "deployment");
        quiet(&mut rt);
        measure(&mut rt, "search Enter", key(Key::Enter, Mods::NONE));
        measure(&mut rt, "search close", key(Key::Escape, Mods::NONE));
        measure(
            &mut rt,
            &format!("quick switcher open ({i})"),
            key(Key::Command('k'), Mods::CMD),
        );
        type_keys(&mut rt, "quick switcher typing", "engineerin");
        quiet(&mut rt);
        measure(
            &mut rt,
            "quick switcher close",
            key(Key::Escape, Mods::NONE),
        );
        measure(&mut rt, &format!("emoji picker open ({i})"), |rt| {
            rt.click("composer-emoji")
        });
        measure(&mut rt, "emoji picker close", key(Key::Escape, Mods::NONE));
        measure(
            &mut rt,
            &format!("Preferences open ({i})"),
            key(Key::Command(','), Mods::CMD),
        );
        measure(&mut rt, "Preferences close", key(Key::Escape, Mods::NONE));
    }
}

#[test]
#[ignore]
fn typing() {
    let text = "the quick brown fox jumps over the lazy dog and keeps running!";
    for (name, id) in [("#firehose", FIRE), ("#design", DESIGN)] {
        let mut rt = ready(false, (1200.0, 800.0));
        open(&mut rt, id);
        rt.click("composer-input");
        quiet(&mut rt);
        type_keys(&mut rt, &format!("typing in {name}"), &text[..60]);
    }
}

/// `count` simulated events, `every` apart (zero: all at once), then quiet.
fn burst(rt: &mut Runtime<State>, name: &str, count: u32, every: Duration) {
    let mut m = Meter::start(rt);
    let start = Instant::now();
    let mut sent = 0;
    let mut n = 0;
    while sent < count {
        while sent < count && start.elapsed() >= every * sent {
            rt.state.demo_tick();
            sent += 1;
        }
        m.frame(rt, DT);
        n += 1;
        sleep_until(start + Duration::from_secs_f64(f64::from(n) * DT));
    }
    m.settle(rt, 15);
    m.report(rt, name);
}

#[test]
#[ignore]
fn incoming() {
    let mut rt = ready(false, (1200.0, 800.0));
    open(&mut rt, FIRE);
    // The tick's event kind rotates in fives: elsewhere, message, reaction, edit, reply.
    for kind in ["elsewhere", "message", "reaction", "edit", "thread reply"] {
        measure(&mut rt, &format!("one event, {kind}"), |rt| {
            rt.state.demo_tick()
        });
    }
    burst(
        &mut rt,
        "100 ticks at once, #firehose open",
        100,
        Duration::ZERO,
    );
    burst(
        &mut rt,
        "100 ticks 10 ms apart, #firehose open",
        100,
        Duration::from_millis(10),
    );
    // A conversation the demo does not send to: its events then land in #firehose.
    let other = ["CDEMOA23", "CDEMOMOV", "CDEMOHLP", "CDEMOREL"]
        .into_iter()
        .find(|id| {
            rt.state.open_channel(id);
            quiet(&mut rt);
            selected(&rt) == *id
        });
    let Some(other) = other else {
        println!("no conversation outside the demo's events could be opened");
        return;
    };
    let before = rt.state.view_state().messages.len();
    burst(
        &mut rt,
        &format!("100 ticks at once, another channel ({other} open)"),
        100,
        Duration::ZERO,
    );
    burst(
        &mut rt,
        &format!("100 ticks 10 ms apart, another channel ({other} open)"),
        100,
        Duration::from_millis(10),
    );
    println!(
        "{other} rows: {before} -> {}",
        rt.state.view_state().messages.len()
    );
}

/// A minute of the app's clock with no input, stepped as a host would: a frame every 1/60 s
/// while the runtime animates, else only at its next wake.
fn simulated_minute(rt: &mut Runtime<State>, name: &str) {
    let (animating, next) = (rt.animating(), rt.next_wake());
    let (start, stats, views) = (rt.clock(), rt.stats, VIEWS.load(Ordering::Relaxed));
    let c = ui_cpu();
    let mut frames = 0u32;
    let mut dirty = 0u32;
    while rt.clock() - start < 60.0 {
        let left = 60.0 - (rt.clock() - start);
        let dt = if rt.animating() {
            DT
        } else {
            match rt.next_wake() {
                Some(w) if w.as_secs_f64() < left => w.as_secs_f64().max(DT),
                _ => break,
            }
        };
        if rt.frame(dt) {
            dirty += 1;
        }
        frames += 1;
    }
    println!(
        "idle 60 s, {name}: animating {animating}, next wake {next:?} | {frames} frames ({dirty} asked to draw), commits {}, views {}, ui {:.1} ms",
        rt.stats.commits - stats.commits,
        VIEWS.load(Ordering::Relaxed) - views,
        ui_cpu() - c,
    );
}

/// 20 s of real time with no input: process CPU with every thread.
fn real_idle(rt: &mut Runtime<State>, name: &str) {
    let secs: u64 = std::env::var("IDLE_SECS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(20);
    let (start, stats) = (Instant::now(), rt.stats);
    let (ui0, proc0) = (ui_cpu(), proc_cpu());
    let (mut frames, mut wakes) = (0u32, 0u32);
    let mut last = Instant::now();
    while start.elapsed().as_secs() < secs {
        rt.drain_headless_handle_updates();
        let woken = rt.needs_commit();
        wakes += u32::from(woken);
        let due = rt.animating()
            || rt
                .next_wake()
                .is_some_and(|w| last.elapsed().as_secs_f64() >= w.as_secs_f64());
        if woken || due {
            rt.frame(last.elapsed().as_secs_f64());
            last = Instant::now();
            frames += 1;
        }
        std::thread::sleep(Duration::from_secs_f64(if rt.animating() {
            DT
        } else {
            0.1
        }));
    }
    println!(
        "real idle {secs} s, {name}: {frames} frames, {wakes} core wakes, commits {}, ui {:.1} ms, proc {:.1} ms",
        rt.stats.commits - stats.commits,
        ui_cpu() - ui0,
        proc_cpu() - proc0,
    );
}

fn idle_report(rt: &mut Runtime<State>, name: &str) {
    simulated_minute(rt, name);
    quiet(rt);
    real_idle(rt, name);
}

#[test]
#[ignore]
fn idle() {
    let mut rt = ready(false, (1200.0, 800.0));
    open(&mut rt, FIRE);
    idle_report(&mut rt, "#firehose, still");
    open(&mut rt, DESIGN);
    idle_report(&mut rt, "#design, animated emoji in view");
    // The animated custom emoji of #design in the newest message of #general, then scrolled
    // away.
    let emoji = (rt.state.view_state().messages.iter())
        .flat_map(|m| {
            let spans = m.spans.iter().filter_map(|s| match s {
                slack_core::Span::Emoji(e) => Some(e),
                _ => None,
            });
            spans.chain(m.reactions.iter().map(|r| &r.emoji))
        })
        .find(|e| format!("{:?}", e.custom).contains("demo-dance"))
        .cloned()
        .expect("the animated emoji in #design");
    open(&mut rt, GENERAL);
    // Twice: the first decode wakes the app, which takes core's view again and drops the edit.
    for _ in 0..2 {
        rt.state.edit_view(|v| {
            let m = v.messages.last_mut().expect("a message");
            let span = slack_core::Span::Emoji(emoji.clone());
            std::sync::Arc::make_mut(m).spans.push(span);
        });
        rt.invalidate();
        quiet(&mut rt);
    }
    let next = rt.next_wake();
    assert!(
        next.is_some_and(|w| w < Duration::from_secs(1)),
        "the emoji does not animate: {next:?}"
    );
    simulated_minute(&mut rt, "#general, one animated emoji in view");
    for _ in 0..8 {
        rt.wheel(700.0, 400.0, 500.0);
        rt.frame(DT);
    }
    quiet(&mut rt);
    idle_report(&mut rt, "#general, animated emoji scrolled away");
    open(&mut rt, LINKS);
    idle_report(&mut rt, "#links, GIF in view");
    for _ in 0..8 {
        rt.wheel(700.0, 400.0, 500.0);
        rt.frame(DT);
    }
    quiet(&mut rt);
    idle_report(&mut rt, "#links, GIF scrolled away");
    open(&mut rt, DESIGN);
    rt.set_live_visible(false);
    rt.update(|s, tx| ui::on_visibility(s, false, tx));
    rt.frame(DT);
    idle_report(&mut rt, "#design, window hidden");
    rt.state.window_closed();
    rt.frame(DT);
    idle_report(&mut rt, "#design, closed to the tray");
}

/// The demo's own events (every 5 s) over 20 s of real time.
#[test]
#[ignore]
fn idle_live() {
    let mut rt = ready(true, (1200.0, 800.0));
    open(&mut rt, FIRE);
    real_idle(&mut rt, "#firehose, live demo events");
}

fn memory(name: &str) {
    println!("memory, {name}: {}, live {:?}", footprint(), live());
    println!("  gauges MB: {}", gauges());
}

/// Who holds the memory: at the start, after 20 conversations, and around the large viewer.
#[test]
#[ignore]
fn memory_owners() {
    let mut rt = ready(false, (1200.0, 2400.0));
    memory("start");
    let rows: Vec<String> = (rt.state.view_state().sections.iter())
        .flat_map(|s| s.rows.iter().map(|r| r.id.clone()))
        .collect();
    for id in rows.iter().cycle().take(20) {
        open(&mut rt, id);
    }
    memory("after 20 conversations");
    open(&mut rt, DESIGN);
    memory("#design");
    let image = rt.state.view_state().messages.iter().rev().find_map(|m| {
        (m.files.iter().find(|f| f.preview.is_some())).map(|f| (m.ts.clone(), f.id.clone()))
    });
    let (ts, id) = image.expect("a picture in #design");
    rt.update(|_, tx| tx.scroll_into_view(ts));
    quiet(&mut rt);
    for round in 1..=3 {
        rt.click(&format!("preview-{id}"));
        quiet(&mut rt);
        memory(&format!("viewer open ({round})"));
        key(Key::Escape, Mods::NONE)(&mut rt);
        quiet(&mut rt);
        memory(&format!("viewer closed ({round})"));
    }
    if let Some(h) = std::env::var("HOLD_SECS")
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
    {
        println!("holding {h} s, pid {}", std::process::id());
        std::thread::sleep(Duration::from_secs(h));
    }
}
