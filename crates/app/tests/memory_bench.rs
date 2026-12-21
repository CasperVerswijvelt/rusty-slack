//! Headless memory benchmark on demo data. `#[ignore]`d: numbers for humans, not the gate.
//!
//! Run: `cargo test --release -p rusty-slack --test memory_bench -- --ignored --nocapture`
//!
//! Opens 20 demo conversations (the 14 rows of the sidebar's view data, #design and its images
//! among them, then the first 6 again), waiting for every image to decode, and prints the
//! process RSS after each of `ROUNDS` rounds. Later rounds should not grow much: growth is a leak.
//! The headless Runtime does not paint, so this leaves out the GPU side. The app's own number is
//! `rusty-slack --demo --script <clicks.json> --start <s> --frames 1 --out <dir>` under
//! `/usr/bin/time -l` (a release build with `--features snap`).

use rune::{Env, ImageCache, Runtime};
use rusty_slack::ui::{self, State};
use slack_core::{DemoWorkspace, Source};
use std::sync::Arc;
use std::time::{Duration, Instant};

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
fn live() -> (u32, f64) {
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
    let mut rt = Runtime::new(state, ui::view, (1200.0, 2400.0), Env::new(true, 1.0));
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
    let mut rt = Runtime::new(state, ui::view, (1200.0, 2400.0), Env::new(true, 1.0));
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
    let mut rt = Runtime::new(state, ui::view, (1200.0, 900.0), Env::new(true, 1.0));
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
    for round in 1..=3 {
        open(&mut rt, "CDEMODSN");
        for _ in 0..120 {
            pump(&mut rt);
        }
        println!("away {round}: RSS {:.1} MB, live {:?}", rss_mb(), live());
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
