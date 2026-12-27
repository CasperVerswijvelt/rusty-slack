//! Headless memory benchmark on demo data. `#[ignore]`d: numbers for humans, not the gate.
//!
//! Run: `cargo nextest run --release -p rusty-slack --test bench memory_bench:: --run-ignored only --no-capture`
//! `LAYOUT=compact` in front measures the Compact layout.
//!
//! The long-session tests (`long_session`, `rebuild_growth`, `image_block_sizes`) also print
//! Rune's named memory gauges (`procwatch`, `rune.el.pool` and so on) and the `footprint` of the
//! process. To see who allocates, build with symbols (`CARGO_PROFILE_RELEASE_STRIP=none
//! CARGO_PROFILE_RELEASE_DEBUG=line-tables-only CARGO_PROFILE_RELEASE_LTO=off`), run the test
//! binary with `MallocStackLogging=1 HOLD_SECS=600` and, from another shell while it holds,
//! `malloc_history <pid> -quiet -callTree -noContent -collapseRecursion`. Demo data only.
//!
//! Opens 20 demo conversations (the 14 rows of the sidebar's view data, #design and its images
//! among them, then the first 6 again), waiting for every image to decode, and prints the
//! process RSS after each of `ROUNDS` rounds. Later rounds should not grow much: growth is a leak.
//! The headless Runtime does not paint, so this leaves out the GPU side. The app's own number is
//! `rusty-slack --demo --script <clicks.json> --start <s> --frames 1 --out <dir>` under
//! `/usr/bin/time -l` (a release build with `--features snap`).

use rune::{Env, ImageCache, Key, Mods, Runtime};
use rusty_slack::ui::{self, State};
use slack_core::{DemoWorkspace, Source};
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::support;

const DT: f64 = 1.0 / 120.0;
const CHANNELS: usize = 20;
const ROUNDS: usize = 3;

/// Resident set size of this process now, in MB (`ps`, so no extra dependency).
fn rss_mb() -> f64 {
    let out = std::process::Command::new("ps")
        .args(["-o", "rss=", "-p", &std::process::id().to_string()])
        .output()
        .expect("ps");
    String::from_utf8_lossy(&out.stdout)
        .trim()
        .parse::<f64>()
        .expect("rss")
        / 1024.0
}

#[cfg(target_os = "macos")]
#[repr(C)]
#[derive(Default)]
struct MallocStats {
    blocks_in_use: u32,
    size_in_use: usize,
    max_size_in_use: usize,
    size_allocated: usize,
}

#[cfg(target_os = "macos")]
unsafe extern "C" {
    fn malloc_zone_statistics(zone: *mut std::ffi::c_void, stats: *mut MallocStats);
}

/// Live heap now: (blocks, MB), from every malloc zone.
pub(crate) fn live() -> (u32, f64) {
    #[cfg(target_os = "macos")]
    {
        let mut s = MallocStats::default();
        unsafe { malloc_zone_statistics(std::ptr::null_mut(), &mut s) };
        (s.blocks_in_use, s.size_in_use as f64 / 1048576.0)
    }
    #[cfg(not(target_os = "macos"))]
    (0, 0.0)
}

fn pump(rt: &mut Runtime<State>) {
    rt.state.refresh();
    rt.invalidate();
    rt.frame(DT);
}

/// Opens `id` and waits until it is selected and its images are decoded.
fn open(rt: &mut Runtime<State>, id: &str) {
    rt.click(id);
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        pump(rt);
        if rt.state.view_state().selected.as_deref() == Some(id) && rt.state.images_settled() {
            return;
        }
        assert!(Instant::now() < deadline, "{id} did not settle");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Live demo (simulated realtime events) left alone: prints the RSS every 20 s for `IDLE_SECS`
/// (default 240). Growth here is a leak in the event path.
#[test]
#[ignore]
fn idle_live_growth() {
    let secs: u64 = std::env::var("IDLE_SECS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(240);
    let state = State::new(
        None,
        Some(Source::Demo {
            live: true,
            workspace: DemoWorkspace::Main,
        }),
        chrono_tz::Tz::UTC,
    );
    let mut rt = Runtime::new(
        support::in_layout(state),
        ui::view,
        (1200.0, 2400.0),
        Env::new(true, 1.0),
    );
    rt.frame(0.0);
    rt.state.set_image_cache(ImageCache::new(Arc::new(|| {})));
    open(&mut rt, "CDEMODSN");
    let start = Instant::now();
    let mut next = 0;
    while start.elapsed().as_secs() < secs {
        pump(&mut rt);
        if start.elapsed().as_secs() >= next {
            println!("t {next:>4} s: RSS {:.1} MB, live {:?}", rss_mb(), live());
            next += 20;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[test]
#[ignore]
fn memory_bench() {
    let state = State::new(
        None,
        Some(Source::Demo {
            live: false,
            workspace: DemoWorkspace::Main,
        }),
        chrono_tz::Tz::UTC,
    );
    // Tall, so every sidebar row is drawn and can be clicked.
    let mut rt = Runtime::new(
        support::in_layout(state),
        ui::view,
        (1200.0, 2400.0),
        Env::new(true, 1.0),
    );
    rt.frame(0.0);
    rt.state.set_image_cache(ImageCache::new(Arc::new(|| {})));
    pump(&mut rt);
    let start = rss_mb();
    let rows: Vec<String> = rt
        .state
        .view_state()
        .sections
        .iter()
        .flat_map(|s| s.rows.iter().map(|r| r.id.clone()))
        .collect();
    assert!(rows.contains(&"CDEMODSN".to_string()), "#design is listed");
    let ids: Vec<String> = rows.iter().cycle().take(CHANNELS).cloned().collect();
    let mut rounds = Vec::new();
    for round in 1..=ROUNDS {
        for id in &ids {
            open(&mut rt, id);
        }
        let (handles, failed) = rt.state.image_counts();
        let now = rss_mb();
        println!("round {round}: RSS {now:.1} MB, {handles} images, {failed} failed");
        rounds.push(now);
    }
    println!(
        "memory: start {start:.1} MB, {} sidebar rows, after {CHANNELS} opens {:.1} MB, round {ROUNDS} {:+.1} MB over the first",
        rows.len(),
        rounds[0],
        rounds[ROUNDS - 1] - rounds[0]
    );
}

/// Footprint, live heap and Rune's gauges under `what`.
fn report(what: &str, rt: &Runtime<State>) {
    let rows = rt.state.view_state().messages.len();
    println!("{what}: {rows} rows, {}, live {:?}", footprint(), live());
    println!("  gauges MB: {}", gauges());
}

/// Scrolls #firehose (10,000 distinct messages) up for `STEPS` wheel steps, printing the RSS.
/// Growth that never levels off is a cache keyed by what was seen.
#[test]
#[ignore]
fn scroll_growth() {
    let steps: usize = std::env::var("STEPS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(2000);
    let state = State::new(
        None,
        Some(Source::Demo {
            live: false,
            workspace: DemoWorkspace::Main,
        }),
        chrono_tz::Tz::UTC,
    );
    let mut rt = Runtime::new(
        support::in_layout(state),
        ui::view,
        (1200.0, 900.0),
        Env::new(true, 1.0),
    );
    rt.frame(0.0);
    rt.state.set_image_cache(ImageCache::new(Arc::new(|| {})));
    open(&mut rt, "CDEMOFIRE");
    println!("start: RSS {:.1} MB, live {:?}", rss_mb(), live());
    for i in 1..=steps {
        rt.wheel(700.0, 400.0, 500.0);
        for _ in 0..3 {
            pump(&mut rt);
        }
        if i % (steps / 10).max(1) == 0 {
            println!("step {i:>5}: RSS {:.1} MB, live {:?}", rss_mb(), live());
        }
    }
    std::thread::sleep(Duration::from_secs(6));
    pump(&mut rt);
    println!(
        "idle 6 s then one frame: RSS {:.1} MB, live {:?}",
        rss_mb(),
        live()
    );
    report("far back", &rt);
    rt.core_mut().trim_unused();
    report("far back, trimmed", &rt);
    for round in 1..=3 {
        open(&mut rt, "CDEMODSN");
        for _ in 0..120 {
            pump(&mut rt);
        }
        report(&format!("away {round}"), &rt);
        // What Rune does every 30 s while busy, and once at rest; headless does neither.
        rt.core_mut().trim_unused();
        report(&format!("away {round}, trimmed"), &rt);
        rt.core_mut().rest();
        report(&format!("away {round}, rested"), &rt);
        open(&mut rt, "CDEMOFIRE");
        for i in 1..=steps / 2 {
            rt.wheel(700.0, 400.0, 500.0);
            pump(&mut rt);
            let _ = i;
        }
        println!(
            "firehose again {round}: RSS {:.1} MB, live {:?}",
            rss_mb(),
            live()
        );
    }
}

/// `footprint` of this process: (physical footprint line, Malloc Small, Malloc Large). Text only,
/// no memory content.
pub(crate) fn footprint() -> String {
    if !cfg!(target_os = "macos") {
        return "footprint: macOS only".into();
    }
    let out = std::process::Command::new("footprint")
        .args(["-p", &std::process::id().to_string()])
        .output()
        .expect("footprint");
    let text = String::from_utf8_lossy(&out.stdout);
    let mut head = String::new();
    let mut cats = Vec::new();
    for l in text.lines() {
        if let Some((_, f)) = l.split_once("Footprint: ") {
            head = f.split(" (").next().unwrap_or("").to_string();
        }
        if let Some(p) = l.trim().strip_prefix("phys_footprint_peak: ") {
            head = format!("{head} (peak {p})");
        }
        if l.ends_with("Malloc Small") || l.ends_with("Malloc Large") || l.ends_with("Malloc Tiny")
        {
            let mut w = l.split_whitespace();
            cats.push(format!(
                "{} {}",
                w.next().unwrap_or(""),
                w.next().unwrap_or("")
            ));
            cats.push(l.rsplit("  ").next().unwrap_or("").trim().to_string());
        }
    }
    format!("footprint {head}, {}", cats.join(" "))
}

/// Rune's named heap and external gauges of 256 KB or more, biggest first: who holds what.
pub(crate) fn gauges() -> String {
    procwatch::gauges()
        .into_iter()
        .filter(|(_, b)| *b >= 256 * 1024)
        .map(|(n, b)| format!("{n} {:.1}", b as f64 / 1048576.0))
        .collect::<Vec<_>>()
        .join(", ")
}

fn key(rt: &mut Runtime<State>, key: Key, mods: Mods) {
    rt.key(rune::KeyEvent { key, mods });
    rt.frame(DT);
}

fn text(rt: &mut Runtime<State>, s: &str) {
    key(rt, Key::Text(s.into()), Mods::NONE);
}

/// Pumps until `done` (20 s at most).
fn until(rt: &mut Runtime<State>, what: &str, done: impl Fn(&State) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while !done(&rt.state) {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        pump(rt);
        std::thread::sleep(Duration::from_millis(5));
    }
    for _ in 0..10 {
        pump(rt);
    }
}

/// A click that a live message moving the list can spoil: false then, the session goes on.
fn try_click(rt: &mut Runtime<State>, k: &str) -> bool {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| rt.click(k))).is_ok()
}

fn has(rt: &Runtime<State>, k: &str) -> bool {
    rt.elements()
        .into_iter()
        .any(|e| e.key.as_deref() == Some(k) && !e.exiting)
}

/// A long session on demo data: each cycle opens every sidebar conversation, scrolls #firehose
/// 10,000 messages back, opens a thread, runs a search and scrolls its results, opens the image
/// viewer and lets animated emoji play. Prints the footprint, `malloc` live blocks and bytes after
/// every cycle. `CYCLES` (default 8), `SCALE` (screen scale, default 1), `RUSTY_SLACK_DEMO_TICK_MS` (demo event period, default 5000), `HOLD_SECS`
/// (pause at the end with the pid printed, for `heap`, `vmmap` and `malloc_history`).
///
/// `cargo nextest run --release -p rusty-slack --test bench long_session --run-ignored only --no-capture`
#[test]
#[ignore]
fn long_session() {
    let env = |k: &str, d: u64| {
        std::env::var(k)
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(d)
    };
    let cycles = env("CYCLES", 8);
    let state = State::new(
        None,
        Some(Source::Demo {
            live: std::env::var("LIVE").map_or(true, |v| v != "0"),
            workspace: DemoWorkspace::Main,
        }),
        chrono_tz::Tz::UTC,
    );
    let scale = std::env::var("SCALE")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(1.0);
    let mut rt = Runtime::new(
        support::in_layout(state),
        ui::view,
        (1200.0, 2400.0),
        Env::new(true, scale),
    );
    rt.on_key = Some(ui::on_key);
    rt.frame(0.0);
    rt.state.set_image_cache(ImageCache::new(Arc::new(|| {})));
    pump(&mut rt);
    let rows: Vec<String> = rt
        .state
        .view_state()
        .sections
        .iter()
        .flat_map(|s| s.rows.iter().map(|r| r.id.clone()))
        .collect();
    println!(
        "pid {}, size_of El {}",
        std::process::id(),
        size_of::<rune::El>()
    );
    println!("start: {}, live {:?}", footprint(), live());
    let started = Instant::now();
    for cycle in 1..=cycles {
        let mut lap = Instant::now();
        let mut phase = |name: &str| {
            print!("{name} {:.1}s, ", lap.elapsed().as_secs_f32());
            lap = Instant::now();
        };
        for id in &rows {
            open(&mut rt, id);
            for _ in 0..10 {
                rt.frame(0.05);
            }
        }
        phase("open all");
        // Far back in #firehose.
        open(&mut rt, "CDEMOFIRE");
        for _ in 0..env("SCROLL", 600) {
            rt.wheel(700.0, 400.0, 500.0);
            for _ in 0..2 {
                pump(&mut rt);
            }
        }
        phase("firehose");
        // A thread in #general.
        open(&mut rt, "CDEMOGEN");
        if let Some(root) = rt
            .state
            .view_state()
            .messages
            .iter()
            .find(|m| m.reply_count > 0)
            .map(|m| m.ts.clone())
        {
            rt.update(|_, tx| tx.scroll_into_view(root.clone()));
            for _ in 0..40 {
                rt.state.refresh();
                rt.invalidate();
                rt.frame(0.05);
            }
            let label = format!("replies-{root}");
            // Under the header is clipped: wheel it down into view, or skip this cycle's thread.
            let y = |rt: &Runtime<State>| {
                rt.elements()
                    .into_iter()
                    .find(|e| e.key.as_deref() == Some(label.as_str()))
                    .map(|e| e.rect[1])
            };
            for _ in 0..20 {
                if y(&rt).is_none_or(|y| y > 230.0) {
                    break;
                }
                rt.wheel(700.0, 400.0, 100.0);
                for _ in 0..10 {
                    rt.frame(0.05);
                }
            }
            // A live message can still move the list under the click: then no thread this cycle.
            if try_click(&mut rt, &label) {
                until(&mut rt, "the thread", |s| s.view_state().thread.is_some());
                rt.click("thread-close");
                for _ in 0..30 {
                    pump(&mut rt);
                }
            }
        }
        phase("thread");
        // Search and scroll the results.
        key(&mut rt, Key::Command('g'), Mods::CMD);
        text(&mut rt, "the");
        key(&mut rt, Key::Enter, Mods::NONE);
        until(&mut rt, "results", |s| {
            s.view_state()
                .search
                .as_ref()
                .is_some_and(|v| v.current().status == slack_core::SearchStatus::Done)
        });
        for _ in 0..40 {
            rt.wheel(700.0, 400.0, 500.0);
            pump(&mut rt);
        }
        key(&mut rt, Key::Escape, Mods::NONE);
        phase("search");
        // The image viewer in #design.
        open(&mut rt, "CDEMODSN");
        let image = rt.state.view_state().messages.iter().rev().find_map(|m| {
            m.files
                .iter()
                .find(|f| f.preview.is_some())
                .map(|f| (m.ts.clone(), f.id.clone()))
        });
        if let Some((ts, id)) = image {
            rt.update(|_, tx| tx.scroll_into_view(ts));
            for _ in 0..30 {
                pump(&mut rt);
            }
            if try_click(&mut rt, &format!("preview-{id}")) {
                for _ in 0..60 {
                    pump(&mut rt);
                    std::thread::sleep(Duration::from_millis(5));
                }
                assert!(has(&rt, "viewer"), "viewer opened");
                key(&mut rt, Key::Escape, Mods::NONE);
            }
        }
        phase("viewer");
        // Animated emoji: frames play for a few seconds.
        open(&mut rt, "CDEMOGEN");
        for _ in 0..240 {
            rt.frame(1.0 / 30.0);
        }
        phase("emoji");
        println!();
        let (handles, failed) = rt.state.image_counts();
        println!(
            "cycle {cycle:>2} ({:>3} s): {}, live {:?}, {handles} images, {failed} failed",
            started.elapsed().as_secs(),
            footprint(),
            live()
        );
        println!("  gauges MB: {}", gauges());
    }
    // Rune's 30 s trim, which headless never runs.
    rt.core_mut().trim_unused();
    report("trimmed", &rt);
    // GIF tiles, then a video's poster in the viewer.
    open(&mut rt, "CDEMOHLP");
    rt.click("composer-emoji");
    for _ in 0..30 {
        pump(&mut rt);
    }
    rt.click("picker-kind-gifs");
    until(&mut rt, "the GIFs", |s| {
        let gifs = s.view_state().gifs.as_ref();
        gifs.is_some_and(|g| g.status == slack_core::GifStatus::Ready) && s.images_settled()
    });
    report("gifs", &rt);
    key(&mut rt, Key::Escape, Mods::NONE);
    rt.update(|s, tx| {
        let v = s.view_state();
        let clip = (v.messages.iter()).find(|m| m.files.iter().any(|f| f.id == "FDEMOCLIP1"));
        tx.scroll_into_view(clip.expect("the demo video").ts.clone());
    });
    for _ in 0..30 {
        pump(&mut rt);
    }
    // Play it in its row, then open it large; a failure says so in the label below.
    for k in ["clip-big-FDEMOCLIP1", "clip-large-FDEMOCLIP1"] {
        try_click(&mut rt, k);
        for _ in 0..60 {
            pump(&mut rt);
            std::thread::sleep(Duration::from_millis(5));
        }
    }
    let shown = if has(&rt, "viewer") {
        ""
    } else {
        " (not shown)"
    };
    report(&format!("video in the viewer{shown}"), &rt);
    key(&mut rt, Key::Escape, Mods::NONE);
    for _ in 0..30 {
        pump(&mut rt);
    }
    rt.core_mut().trim_unused();
    report("video closed, trimmed", &rt);
    // What Rune does for a closed window.
    rt.core_mut().drop_images();
    rt.core_mut().rest();
    report("closed", &rt);
    let hold = env("HOLD_SECS", 0);
    if hold > 0 {
        println!("holding {hold} s, pid {}", std::process::id());
        let end = Instant::now() + Duration::from_secs(hold);
        while Instant::now() < end {
            pump(&mut rt);
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}

/// An animated or still GIF `side` x `side`, distinct per `seed`.
fn gif_of(side: u16, seed: usize) -> Vec<u8> {
    let mut out = Vec::new();
    let mut enc = gif::Encoder::new(&mut out, side, side, &[0, 0, 0, 255, 255, 255]).unwrap();
    let mut px = vec![0u8; side as usize * side as usize];
    px[seed] = 1;
    let f = gif::Frame {
        width: side,
        height: side,
        buffer: px.into(),
        ..gif::Frame::default()
    };
    enc.write_frame(&f).unwrap();
    drop(enc);
    out
}

/// What one decoded image costs on the heap, per side length: the block sizes `heap` shows.
#[test]
#[ignore]
fn image_block_sizes() {
    let cache = ImageCache::new(Arc::new(|| {}));
    for side in [32u16, 48, 64, 72, 96, 128, 192, 256] {
        let (b0, m0) = live();
        let mut held = Vec::new();
        for n in 0..100 {
            let img = cache.load(gif_of(side, n));
            img.wait().unwrap();
            img.warm();
            held.push(img);
        }
        let (b1, m1) = live();
        println!(
            "{side}x{side}: {:.0} bytes and {:.1} blocks per image, decoded_bytes {}, rgba {}",
            (m1 - m0) * 1048576.0 / 100.0,
            (b1 as f64 - b0 as f64) / 100.0,
            held[0].decoded_bytes(),
            side as usize * side as usize * 4
        );
    }
    // A 128 x 128 source decoded for a draw of `px` pixels (`load_scaled`, as the app does).
    for px in [32u32, 44, 64, 88, 128] {
        let (b0, m0) = live();
        let mut held = Vec::new();
        for n in 0..100 {
            let img = cache.load_scaled(gif_of(128, n), px as f32, 1.0);
            img.wait().unwrap();
            img.warm();
            held.push(img);
        }
        let (b1, m1) = live();
        println!(
            "128x128 at {px} px: {:.0} bytes and {:.1} blocks per image, decoded_bytes {}",
            (m1 - m0) * 1048576.0 / 100.0,
            (b1 as f64 - b0 as f64) / 100.0,
            held[0].decoded_bytes()
        );
    }
}

/// Idle rebuilds: the same screen redrawn `FRAMES` times (default 3000) with no input. Live bytes
/// that keep rising are views kept from earlier frames.
#[test]
#[ignore]
fn rebuild_growth() {
    let frames: usize = std::env::var("FRAMES")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(3000);
    let state = State::new(
        None,
        Some(Source::Demo {
            live: false,
            workspace: DemoWorkspace::Main,
        }),
        chrono_tz::Tz::UTC,
    );
    let mut rt = Runtime::new(
        support::in_layout(state),
        ui::view,
        (1200.0, 900.0),
        Env::new(true, 1.0),
    );
    rt.frame(0.0);
    rt.state.set_image_cache(ImageCache::new(Arc::new(|| {})));
    open(&mut rt, "CDEMOGEN");
    for i in 0..=frames {
        if i % (frames / 6).max(1) == 0 {
            println!("frame {i:>5}: RSS {:.1} MB, live {:?}", rss_mb(), live());
            println!("  gauges MB: {}", gauges());
        }
        pump(&mut rt);
    }
    // `HOLD_SECS`: wait with the pid printed, for `malloc_history`.
    if let Some(h) = std::env::var("HOLD_SECS")
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
    {
        println!("holding {h} s, pid {}", std::process::id());
        std::thread::sleep(Duration::from_secs(h));
    }
}
