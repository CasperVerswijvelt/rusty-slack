//! Headless benchmark of a long channel full of pictures (`picture_scene`): memory, decodes,
//! scrolling, idle work and row heights. All `#[ignore]`d: numbers for humans, not the gate.
//!
//! Run, one at a time, each test a process of its own:
//! `cargo nextest run --release -p rusty-slack --test bench picture_bench:: --run-ignored only --no-capture -j1`
//!
//! `PICTURES_VMMAP=1` adds `footprint` and `vmmap -summary` of the test's own process to every
//! memory report.
//!
//! Wired as `action_bench` is: core and the decoders wake the UI through the `AppHandle`, frames
//! run at 60 Hz of real time. Painting and the GPU are not in it, so no atlas memory either.

use rune::{App, AppSpec, Env};
use rusty_slack::ui::{self, State};
use slack_core::MediaKey;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::Ordering::Relaxed;
use std::time::{Duration, Instant};

use crate::action_bench::{pct, proc_cpu, sleep_until, ui_cpu};
use crate::picture_rig::*;
use crate::picture_scene::{HOME, Kind, MESSAGES, PICTURES, Scene};

pub(crate) fn scene() -> Scene {
    let t = Instant::now();
    let scene = Scene::generate();
    let mut kinds: HashMap<Kind, (usize, u32)> = HashMap::new();
    for p in scene.pictures.values() {
        let k = kinds.entry(p.kind).or_default();
        k.0 += 1;
        k.1 += p.frames;
    }
    println!(
        "scene: {MESSAGES} messages, {} pictures ({kinds:?} as (count, frames)), {:.1} MB encoded on disk, generated in {:.1} s",
        scene.pictures.len(),
        scene.encoded as f64 / MB,
        t.elapsed().as_secs_f64()
    );
    scene
}

#[test]
#[ignore]
fn pictures_memory() {
    let scene = scene();
    let mut b = start(&scene, 1.0, true);
    b.rt.core_mut().trim_unused();
    b.rt.core_mut().rest();
    b.report(&scene, "before opening");
    b.open(PICTURES);
    b.settle();
    b.report(&scene, "after opening");
    b.scroll_to_top();
    let rows = b.rt.state.view_state().messages.len();
    b.report(&scene, &format!("scrolled through ({rows} rows loaded)"));
    b.open(HOME);
    b.frames(120);
    b.report(&scene, "after leaving");
    b.rt.core_mut().trim_unused();
    b.report(&scene, "after the pool trim");
    b.rt.core_mut().rest();
    b.report(&scene, "at rest");
    b.rt.state.window_closed();
    b.frames(30);
    b.rt.core_mut().drop_images();
    b.rt.core_mut().rest();
    b.report(&scene, "window closed");
}

#[derive(Default)]
struct Pass {
    ms: Vec<f64>,
    instructions: u64,
    allocs: u64,
    ui_allocs: u64,
    travelled: f32,
}

/// Scrolls `dir` (1 up, -1 down) until `done`, `STEP` points a frame. What the check itself
/// costs is taken out of the counts.
fn pass(b: &mut Bench, dir: f32, done: impl Fn(&Bench) -> bool) -> Pass {
    let mut p = Pass::default();
    let count = || (usage().2, ALLOCS.load(Relaxed), UI_ALLOCS.load(Relaxed));
    let mut from = count();
    let add = |p: &mut Pass, from: (u64, u64, u64), to: (u64, u64, u64)| {
        p.instructions += to.0 - from.0;
        p.allocs += to.1 - from.1;
        p.ui_allocs += to.2 - from.2;
    };
    for i in 1.. {
        assert!(i < 40_000, "no end");
        let t = ui_cpu();
        b.wheel(dir * STEP);
        let wheel = ui_cpu() - t;
        p.ms.push(wheel + b.frame());
        p.travelled += STEP;
        if i % 15 == 0 {
            add(&mut p, from, count());
            let over = done(b);
            from = count();
            if over {
                break;
            }
        }
    }
    p
}

/// The message list's height in points: what a screen of it is.
fn screen(b: &Bench) -> f32 {
    let list = (b.rt.elements().into_iter()).find(|e| e.key.as_deref() == Some("rows"));
    list.map_or(b.height, |e| e.rect[3].min(b.height))
}

fn print_pass(name: &str, p: &Pass, screen: f32) {
    let screens = f64::from(p.travelled / screen);
    println!(
        "{name}: {screens:.0} screens of {screen:.0} pt, {} frames | per screen: {:.1} M instructions, {:.0} allocations ({:.0} on the UI thread) | UI ms per frame p50 {:.2} p95 {:.2} p99 {:.2} slowest {:.2}",
        p.ms.len(),
        p.instructions as f64 / screens / 1e6,
        p.allocs as f64 / screens,
        p.ui_allocs as f64 / screens,
        pct(&p.ms, 0.5),
        pct(&p.ms, 0.95),
        pct(&p.ms, 0.99),
        pct(&p.ms, 1.0),
    );
}

/// Up (pictures arriving), down, up again, down.
fn two_passes(b: &mut Bench, name: &str, top: impl Fn(&Bench) -> bool) {
    let h = screen(b);
    let newest = b.newest();
    let bottom = |b: &Bench| b.in_view(&newest);
    let first = pass(b, 1.0, &top);
    print_pass(&format!("{name}, first pass up"), &first, h);
    let down = pass(b, -1.0, bottom);
    print_pass(&format!("{name}, back down"), &down, h);
    let second = pass(b, 1.0, &top);
    print_pass(&format!("{name}, second pass up"), &second, h);
    let cpu = proc_cpu();
    print_pass(&format!("{name}, down again"), &pass(b, -1.0, bottom), h);
    println!(
        "{name}: process CPU of that pass {:.0} ms",
        proc_cpu() - cpu
    );
}

#[test]
#[ignore]
fn pictures_scroll() {
    count_allocations();
    let scene = scene();
    let mut b = start(&scene, 1.0, true);
    b.open(PICTURES);
    b.settle();
    two_passes(&mut b, "pictures", Bench::at_top);
    println!(
        "pictures: peak footprint {:.1} MB, peak live heap {:.1} MB, {}",
        b.peak_footprint as f64 / MB,
        b.peak_live,
        b.held(&scene)
    );
}

/// The same passes over the demo's #firehose, text alone, as far up as 40,000 points.
#[test]
#[ignore]
fn text_scroll() {
    count_allocations();
    let spec = AppSpec {
        on_key: Some(ui::on_key),
        poll: Some(ui::poll),
        fonts: rusty_slack::FONTS,
        families: ("Lato, Inter", "ui-monospace"),
        setup: Some(|s: &mut State, waker| s.setup(waker)),
        ..AppSpec::without_init("bench", SIZE, ui::view)
    };
    let app = App::new(spec);
    let handle = app.handle();
    let ui_handle = handle.clone();
    let rt = app
        .init(move || State::demo(Some(ui_handle), false, chrono_tz::Tz::UTC, None))
        .headless_runtime(SIZE, Env::new(true, 1.0));
    let mut b = Bench {
        rt,
        handle,
        scale: 1.0,
        height: SIZE.1,
        due: Instant::now(),
        peak_live: 0.0,
        peak_footprint: 0,
        _core_threads: tokio::runtime::Builder::new_current_thread()
            .build()
            .expect("tokio"),
    };
    b.rt.frame(0.0);
    b.settle();
    b.open("CDEMOFIRE");
    b.settle();
    let h = screen(&b);
    let newest = b.newest();
    // A fixed distance: 10,000 messages have no near top.
    let steps = |b: &mut Bench, dir: f32| {
        let left = std::cell::Cell::new(1000usize / 15);
        pass(b, dir, |_| {
            left.set(left.get() - 1);
            left.get() == 0
        })
    };
    print_pass("#firehose, first pass up", &steps(&mut b, 1.0), h);
    let bottom = |b: &Bench| b.in_view(&newest);
    print_pass("#firehose, back down", &pass(&mut b, -1.0, bottom), h);
    print_pass("#firehose, second pass up", &steps(&mut b, 1.0), h);
    print_pass("#firehose, down again", &pass(&mut b, -1.0, bottom), h);
    println!(
        "#firehose: peak footprint {:.1} MB, peak live heap {:.1} MB, scale {}",
        b.peak_footprint as f64 / MB,
        b.peak_live,
        b.scale
    );
}

/// From the newest message to the oldest loaded one (the first page) in about a second.
#[test]
#[ignore]
fn pictures_flick() {
    let scene = scene();
    let mut b = start(&scene, 1.0, true);
    b.open(PICTURES);
    b.settle();
    let rows = b.rt.state.view_state().messages.len();
    let oldest = b.oldest_loaded();
    let held_before = b.rt.state.held_images().1.len();
    b.rt.state.record_commands();
    let (mut ms, mut shown) = (Vec::new(), HashSet::new());
    let t = Instant::now();
    let mut frames = 0;
    while frames < 120 && !b.in_view(&oldest) {
        b.wheel(450.0);
        ms.push(b.frame());
        shown.extend(b.rows().into_iter().map(|(ts, _)| ts));
        frames += 1;
    }
    let flick = t.elapsed().as_secs_f64();
    let asked = b.rt.state.media_requests();
    let visible: HashSet<MediaKey> = (b.rows().iter())
        .filter_map(|(ts, _)| scene.rows.get(ts))
        .flatten()
        .cloned()
        .collect();
    let stopped = Instant::now();
    let (mut seen, mut all) = (None, None);
    while seen.is_none() || all.is_none() {
        if stopped.elapsed() >= Duration::from_secs(30) {
            let held = b.rt.state.held_images().1;
            let missing: Vec<Kind> = (visible.iter())
                .filter(|k| !held.iter().any(|h| &h.key == *k && h.size.is_some()))
                .map(|k| scene.pictures[k].kind)
                .collect();
            panic!("never loaded, missing in view: {missing:?}");
        }
        b.frame();
        let held = b.rt.state.held_images().1;
        let done: HashSet<&MediaKey> = (held.iter())
            .filter(|h| h.size.is_some())
            .map(|h| &h.key)
            .collect();
        let at = stopped.elapsed().as_secs_f64() * 1000.0;
        if seen.is_none() && visible.iter().all(|k| done.contains(k)) {
            seen = Some(at);
        }
        if all.is_none() && b.rt.state.images_settled() {
            all = Some(at);
        }
    }
    b.settle();
    let unique: HashSet<&MediaKey> = asked.iter().collect();
    let wanted = unique.iter().filter(|k| visible.contains(k)).count();
    let decoded = b.rt.state.held_images().1;
    println!(
        "flick: {rows} rows loaded, {frames} frames in {flick:.2} s, {} rows passed | {} loads asked ({} distinct), {wanted} of them for rows still in view at the end ({} pictures there) | UI ms p95 {:.2} slowest {:.2}",
        shown.len(),
        asked.len(),
        unique.len(),
        visible.len(),
        pct(&ms, 0.95),
        pct(&ms, 1.0),
    );
    println!(
        "flick: pictures in view decoded {:.0} ms after the stop, every load done after {:.0} ms; handles {held_before} -> {}, {}",
        seen.unwrap_or(0.0),
        all.unwrap_or(0.0),
        decoded.len(),
        b.held(&scene)
    );
}

/// The pictures the rows in view draw that are not decoded, and the decoded bytes of those that
/// are.
fn in_view_pictures(b: &Bench, scene: &Scene) -> (usize, usize) {
    let (_, held) = b.rt.state.held_images();
    let held: HashMap<&MediaKey, usize> = (held.iter())
        .filter(|h| h.size.is_some())
        .map(|h| (&h.key, h.bytes))
        .collect();
    let shown: HashSet<&MediaKey> = (b.rows().iter())
        .filter_map(|(ts, _)| scene.rows.get(ts))
        .flatten()
        .collect();
    let missing = shown.iter().filter(|k| !held.contains_key(*k)).count();
    (missing, shown.iter().filter_map(|k| held.get(k)).sum())
}

/// What scrolling back costs in placeholders in a large window at 2x: ten screens up, then five
/// back down and up again.
#[test]
#[ignore]
fn pictures_back() {
    let scene = scene();
    let mut b = start_sized(&scene, (1800.0, 1200.0), 2.0, true, None);
    b.open(PICTURES);
    b.settle();
    let h = screen(&b);
    let steps = |screens: f32| (screens * h / STEP) as usize;
    let mut most = 0;
    for _ in 0..steps(10.0) {
        b.wheel(STEP);
        b.frame();
        most = most.max(in_view_pictures(&b, &scene).1);
    }
    b.settle();
    println!(
        "largest view: {:.1} MB of pixels, {}",
        most as f64 / MB,
        b.held(&scene)
    );
    for (dir, name) in [(-1.0, "back down"), (1.0, "up again")] {
        let (mut frames, mut most) = (0, 0);
        for _ in 0..steps(5.0) {
            b.wheel(dir * STEP);
            b.frame();
            let missing = in_view_pictures(&b, &scene).0;
            frames += usize::from(missing > 0);
            most = most.max(missing);
        }
        println!(
            "{name} 5 screens: {frames} of {} frames with a placeholder, at most {most} at once",
            steps(5.0)
        );
    }
}

/// Puts the row `ts` into view.
fn show(b: &mut Bench, ts: &str) {
    let at = ts.to_string();
    b.rt.update(move |_, tx| tx.scroll_into_view(at));
    b.settle();
    assert!(b.in_view(ts), "{ts} is not in view");
}

/// The host's loop for `IDLE_SECS`: a frame when the app is woken or one is due. The process
/// CPU leaves out what this loop itself takes: it is the decoders, core and the frames.
fn idle_of(b: &mut Bench, scene: &Scene, name: &str) {
    let secs: u64 = std::env::var("IDLE_SECS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(20);
    let gifs = (b.rows().iter())
        .filter(|(ts, _)| scene.gifs.contains(ts))
        .count();
    let (start, commits, instructions) = (Instant::now(), b.rt.stats.commits, usage().2);
    let (ui0, proc0) = (ui_cpu(), proc_cpu());
    let (mut frames, mut ui) = (0u32, 0.0);
    let mut last = Instant::now();
    while start.elapsed().as_secs() < secs {
        b.rt.drain_headless_handle_updates();
        let since = last.elapsed().as_secs_f64();
        let due = (b.rt.animating() && since >= DT)
            || b.rt.next_wake().is_some_and(|w| since >= w.as_secs_f64());
        if due || b.rt.needs_commit() {
            let t = ui_cpu();
            b.rt.frame(since);
            for id in b.rt.core_mut().take_after_presented() {
                b.rt.core_mut()
                    .answer_after_presented(id, rune::PresentedOutcome::Presented(None));
            }
            ui += ui_cpu() - t;
            last = Instant::now();
            frames += 1;
        }
        sleep_until(Instant::now() + Duration::from_millis(2));
    }
    let loop_ms = ui_cpu() - ui0 - ui;
    println!(
        "idle {secs} s, {name} ({gifs} GIF rows in the window): {frames} frames, commits {}, ui {ui:.1} ms, process {:.1} ms, {:.0} M instructions",
        b.rt.stats.commits - commits,
        proc_cpu() - proc0 - loop_ms,
        (usage().2 - instructions) as f64 / 1e6
    );
}

#[test]
#[ignore]
fn pictures_idle() {
    let scene = scene();
    let mut b = start(&scene, 1.0, true);
    idle_of(&mut b, &scene, "home, text alone");
    b.open(PICTURES);
    b.settle();
    idle_of(&mut b, &scene, "pictures, bottom (avatars only)");
    let gif = scene.gifs.last().expect("a GIF").clone();
    let newest = b.newest();
    show(&mut b, &gif);
    idle_of(&mut b, &scene, "GIFs in view");
    for _ in 0..200 {
        if b.in_view(&newest) {
            break;
        }
        b.wheel(-400.0);
        b.frame();
    }
    b.settle();
    idle_of(&mut b, &scene, "GIFs scrolled out of view");
    show(&mut b, &gif);
    b.rt.set_system_reduced_motion(true);
    b.rt.invalidate();
    b.settle();
    idle_of(&mut b, &scene, "GIFs in view, Reduce Motion");
    b.rt.set_system_reduced_motion(false);
    b.rt.invalidate();
    b.settle();
    idle_of(&mut b, &scene, "GIFs in view again");
    b.rt.set_live_visible(false);
    b.rt.update(|s, tx| ui::on_visibility(s, false, tx));
    b.frames(2);
    idle_of(&mut b, &scene, "GIFs in view, window hidden");
}

/// Every row's height with placeholders against its height once its pictures are in.
#[test]
#[ignore]
fn pictures_rows() {
    let scene = scene();
    let mut b = start(&scene, 1.0, false);
    b.open(PICTURES);
    let walk = |b: &mut Bench, dir: f32, decoded: bool| {
        let mut heights: HashMap<String, f32> = HashMap::new();
        let newest = b.newest();
        for i in 0.. {
            assert!(i < 2000, "no end");
            // Till the pictures are in, the rows' entrance and the page's fade are over.
            b.settle_with(decoded);
            heights.extend(b.rows());
            let over = match dir > 0.0 {
                true => b.at_top(),
                false => b.in_view(&newest),
            };
            if over {
                break;
            }
            b.wheel(dir * 300.0);
        }
        heights
    };
    let before = walk(&mut b, 1.0, false);
    let (_, held) = b.rt.state.held_images();
    assert!(held.is_empty(), "no decoder yet");
    b.decode();
    b.settle();
    let after = walk(&mut b, -1.0, true);
    let mut by_kind: HashMap<&str, (usize, usize, f32)> = HashMap::new();
    for (ts, was) in &before {
        let Some(now) = after.get(ts) else { continue };
        let k = by_kind.entry(scene.row_kind[ts]).or_default();
        let d = (now - was).abs();
        k.0 += 1;
        k.1 += usize::from(d > 0.5);
        k.2 = k.2.max(d);
    }
    let (bytes, held) = b.rt.state.held_images();
    println!(
        "rows: {} measured before, {} after; per kind (compared, changed, largest change in pt): {by_kind:?}; {} handles, {:.1} MB at the end",
        before.len(),
        after.len(),
        held.len(),
        bytes as f64 / MB
    );
}

/// Decoded px against drawn px, per kind, at scale 1 and 2.
#[test]
#[ignore]
fn pictures_sizes() {
    let scene = scene();
    for scale in [1.0, 2.0] {
        let mut b = start(&scene, scale, true);
        b.open(PICTURES);
        b.settle();
        // kind -> (source, decoded, bytes, frames, drawn box in points)
        let mut seen: HashMap<String, String> = HashMap::new();
        for _ in 0..40 {
            b.settle();
            let drawn: Vec<(String, [f32; 4])> = (b.rt.elements().into_iter())
                .filter_map(|e| Some((e.key?, e.rect)))
                .filter(|(k, _)| k.starts_with("preview-"))
                .collect();
            let held = b.rt.state.held_images().1;
            for (ts, _) in b.rows() {
                let kind = scene.row_kind[&ts];
                for key in &scene.rows[&ts] {
                    let p = &scene.pictures[key];
                    let Some(h) = held.iter().find(|h| &h.key == key) else {
                        continue;
                    };
                    let Some([w, ht]) = h.size else { continue };
                    let label = match p.kind {
                        Kind::Avatar => format!("avatar, source {}", p.source.0),
                        Kind::Emoji => "emoji".into(),
                        _ => kind.to_string(),
                    };
                    seen.entry(label).or_insert_with(|| {
                        format!(
                            "source {}x{}, decoded {w}x{ht}, {:.2} MB, {} of {} frames held",
                            p.source.0,
                            p.source.1,
                            h.bytes as f64 / MB,
                            h.frames,
                            p.frames
                        )
                    });
                }
            }
            let mut boxes: Vec<String> = drawn
                .iter()
                .filter(|(k, _)| {
                    !["-open-", "-image-", "-actions-", "-download-"]
                        .iter()
                        .any(|part| k.contains(part))
                })
                .map(|(k, r)| format!("{k} {:.0}x{:.0}", r[2], r[3]))
                .collect();
            boxes.sort();
            for line in boxes {
                let group: String = line.chars().take_while(|c| !c.is_ascii_digit()).collect();
                let size = line.rsplit(' ').next().unwrap_or("").to_string();
                seen.entry(format!("box {group} {size}")).or_default();
            }
            b.wheel(500.0);
        }
        let mut lines: Vec<String> = seen.iter().map(|(k, v)| format!("{k}: {v}")).collect();
        lines.sort();
        println!("scale {scale}:\n  {}", lines.join("\n  "));
    }
}
