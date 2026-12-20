//! Headless memory benchmark on demo data. `#[ignore]`d: numbers for humans, not the gate.
//!
//! Run: `cargo test --release -p rusty-slack --test memory_bench -- --ignored --nocapture`
//!
//! Opens 20 demo conversations (the 14 in the sidebar, #design and its images among them, six
//! repeated), waiting for every image to decode, three times over, printing the process RSS after
//! each round. Later rounds should not grow much: growth is a leak.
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
        "memory: start {start:.1} MB, after {CHANNELS} channels {:.1} MB, round {ROUNDS} {:+.1} MB over the first",
        rounds[0],
        rounds[ROUNDS - 1] - rounds[0]
    );
}
