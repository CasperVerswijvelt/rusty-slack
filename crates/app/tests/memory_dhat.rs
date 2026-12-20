//! Heap profile of invalidated frames on demo data. `#[ignore]`d: for humans, not the gate.
//!
//! Run: `CARGO_PROFILE_RELEASE_DEBUG=line-tables-only DHAT_FRAMES=600 cargo test --release -p
//! rusty-slack --test memory_dhat -- --ignored --nocapture`, then again with another frame count
//! and compare the retained sites in the `dhat-heap.json` it writes (open it in the dhat viewer).
//! `DHAT_TRIVIAL=1` profiles the 200-node view with no app code instead.

use rune::{Env, Runtime};
use rusty_slack::ui::{self, State};
use slack_core::{DemoWorkspace, Source};

#[global_allocator]
static ALLOC: dhat::Alloc = dhat::Alloc;

#[test]
#[ignore]
fn heap_profile() {
    let frames: usize = std::env::var("DHAT_FRAMES")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(600);
    let _profiler = dhat::Profiler::new_heap();
    if std::env::var("DHAT_TRIVIAL").is_ok() {
        fn v(_: &(), _: &mut rune::Cx<()>) -> rune::El {
            let mut c = rune::col();
            for _ in 0..200 {
                c = c.child(rune::row());
            }
            c
        }
        let mut rt = Runtime::new((), v, (1200.0, 2400.0), Env::new(true, 1.0));
        rt.frame(0.0);
        for _ in 0..frames {
            rt.invalidate();
            rt.frame(1.0 / 120.0);
        }
        let s = dhat::HeapStats::get();
        println!("trivial {frames} frames: live {} bytes", s.curr_bytes);
        std::mem::forget(rt); // keep it live in the profile
        return;
    }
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
    for _ in 0..frames {
        rt.state.refresh();
        rt.invalidate();
        rt.frame(1.0 / 120.0);
    }
    let s = dhat::HeapStats::get();
    println!("app {frames} frames: live {} bytes", s.curr_bytes);
    std::mem::forget(rt); // keep it live in the profile
}
