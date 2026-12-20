//! Headless memory benchmark on demo data. `#[ignore]`d: numbers for humans, not the gate.
//!
//! Run: `cargo test --release -p rusty-slack --test memory_bench -- --ignored --nocapture`
//!
//! Opens 20 demo conversations (the 14 in the sidebar, #design and its images among them, six
//! repeated), waiting for every image to decode, three times over, printing the process RSS after
//! each round. Later rounds should not grow much: growth is a leak.
//! `BENCH_ROUNDS=n` sets the rounds, `BENCH_IDLE=1` pumps frames without opening anything.
//! The headless Runtime does not paint, so this leaves out the GPU side. The app's own number is
//! `rusty-slack --demo --script <clicks.json> --start <s> --frames 1 --out <dir>` under
//! `/usr/bin/time -l` (a release build with `--features snap`).

use rune::{Env, ImageCache, Runtime};
use rusty_slack::ui::{self, State};
use slack_core::{DemoWorkspace, Source};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Counts live heap bytes, to tell a Rust-side leak from allocator retention.
struct Counting;
static LIVE: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);
unsafe impl std::alloc::GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: std::alloc::Layout) -> *mut u8 {
        LIVE.fetch_add(l.size() as isize, std::sync::atomic::Ordering::Relaxed);
        unsafe { std::alloc::System.alloc(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: std::alloc::Layout) {
        LIVE.fetch_sub(l.size() as isize, std::sync::atomic::Ordering::Relaxed);
        unsafe { std::alloc::System.dealloc(p, l) }
    }
    unsafe fn realloc(&self, p: *mut u8, l: std::alloc::Layout, n: usize) -> *mut u8 {
        LIVE.fetch_add(
            n as isize - l.size() as isize,
            std::sync::atomic::Ordering::Relaxed,
        );
        unsafe { std::alloc::System.realloc(p, l, n) }
    }
}
#[global_allocator]
static ALLOC: Counting = Counting;

/// Live heap bytes now, in MB.
fn heap_mb() -> f64 {
    LIVE.load(std::sync::atomic::Ordering::Relaxed) as f64 / 1048576.0
}

const DT: f64 = 1.0 / 120.0;
const CHANNELS: usize = 20;
const ROUNDS: usize = 3;

/// Rounds to run: `BENCH_ROUNDS=15` overrides the default.
fn rounds_to_run() -> usize {
    std::env::var("BENCH_ROUNDS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(ROUNDS)
}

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

#[test]
#[ignore]
fn trivial_view_growth() {
    // A 200-node view with no app code: heap still grows per committed frame (about 2.3 MB per
    // 60 frames) until about 1100 frames, then stays flat. Rune keeps it, not this crate.
    fn v(_: &(), _: &mut rune::Cx<()>) -> rune::El {
        let mut c = rune::col();
        for _ in 0..200 {
            c = c.child(rune::row());
        }
        c
    }
    let mut rt = Runtime::new((), v, (1200.0, 2400.0), Env::new(true, 1.0));
    rt.frame(0.0);
    for round in 1..=30 {
        for _ in 0..60 {
            rt.invalidate();
            rt.frame(DT);
        }
        println!("trivial round {round}: heap {:.2} MB", heap_mb());
    }
}

/// The per-frame growth is Rune's thread-local `ElPool` (recycled child and string buffers, capped
/// at 40 + 16 + 6 MiB plus text specs) filling toward its caps, not a leak: `trim_pool` gives
/// it back. Rune trims it at rest (`Runtime::trim_unused`); this headless loop never rests. Prints
/// the heap per 60 frames, then after `trim_pool`.
#[test]
#[ignore]
fn pool_is_the_growth() {
    let state = State::new(
        None,
        Some(Source::Demo {
            live: false,
            workspace: DemoWorkspace::Main,
        }),
        chrono_tz::Tz::UTC,
    );
    let mut rt = Runtime::new(state, ui::view, (1200.0, 2400.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let base = heap_mb();
    for round in 1..=20 {
        for _ in 0..60 {
            pump(&mut rt);
        }
        println!(
            "round {round}: heap {:.2} MB ({:+.2} over start)",
            heap_mb(),
            heap_mb() - base
        );
    }
    let before = heap_mb();
    rune::el::pool::trim_pool();
    println!("trim_pool: heap {before:.2} -> {:.2} MB", heap_mb());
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
    let mut rt = Runtime::new(state, ui::view, (1200.0, 2400.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.state.set_image_cache(ImageCache::new(Arc::new(|| {})));
    pump(&mut rt);
    let start = rss_mb();
    // The demo sidebar has 14 conversations: cycle through them for 20 opens.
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
    let total = rounds_to_run();
    for round in 1..=total {
        if std::env::var("BENCH_IDLE").is_ok() {
            for _ in 0..CHANNELS * 3 {
                pump(&mut rt);
            }
        } else {
            for id in &ids {
                open(&mut rt, id);
            }
        }
        let (handles, failed) = rt.state.image_counts();
        let now = rss_mb();
        println!("round {round}: RSS {now:.1} MB, heap {:.2} MB,", heap_mb());
        println!("round {round}: RSS {now:.1} MB, {handles} images, {failed} failed");
        rounds.push(now);
    }
    println!(
        "memory: start {start:.1} MB, after {CHANNELS} channels {:.1} MB, round {total} {:+.1} MB over the first",
        rounds[0],
        rounds[total - 1] - rounds[0]
    );
}
