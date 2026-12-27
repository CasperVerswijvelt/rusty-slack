//! The harness of `picture_bench`: the app on a picture scene, its frames, and what the process
//! used.

use rune::{App, AppSpec, Env, Runtime};
use rusty_slack::ui::{self, State};
use slack_core::{Core, MediaKey, MediaOptions};
use std::collections::HashSet;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering::Relaxed};
use std::time::{Duration, Instant};

use crate::action_bench::{sleep_until, ui_cpu};
use crate::memory_bench::{gauges, live};
use crate::picture_scene::{HOME, MESSAGES, Scene};
use crate::slow_source::SlowSource;

pub(crate) const DT: f64 = 1.0 / 60.0;
pub(crate) const SIZE: (f32, f32) = (1200.0, 800.0);
/// Points a scroll step moves: 2,400 a second.
pub(crate) const STEP: f32 = 40.0;
pub(crate) const MB: f64 = 1024.0 * 1024.0;

unsafe extern "C" {
    fn proc_pid_rusage(pid: i32, flavor: i32, buffer: *mut u64) -> i32;
    fn pthread_self() -> usize;
    /// libmalloc's hook, called for every allocation and free while set.
    static mut malloc_logger: Option<unsafe extern "C" fn(u32, usize, usize, usize, usize, u32)>;
}

/// (footprint, its lifetime peak, instructions) of this process.
pub(crate) fn usage() -> (u64, u64, u64) {
    // `rusage_info_v4`: a 16 byte uuid, then 35 counters.
    let mut r = [0u64; 37];
    unsafe { proc_pid_rusage(std::process::id() as i32, 4, r.as_mut_ptr()) };
    (r[9], r[30], r[31])
}

/// With `PICTURES_VMMAP` set, macOS's own account of this process's memory, by region.
pub(crate) fn dump_memory() {
    if std::env::var_os("PICTURES_VMMAP").is_none() {
        return;
    }
    let pid = std::process::id().to_string();
    for (tool, flag) in [("footprint", None), ("vmmap", Some("-summary"))] {
        let run = std::process::Command::new(tool)
            .args(flag)
            .arg(&pid)
            .status();
        if let Err(e) = run {
            println!("{tool}: {e}");
        }
    }
}

pub(crate) static ALLOCS: AtomicU64 = AtomicU64::new(0);
pub(crate) static UI_ALLOCS: AtomicU64 = AtomicU64::new(0);
pub(crate) static UI_THREAD: AtomicUsize = AtomicUsize::new(0);

unsafe extern "C" fn count(kind: u32, _: usize, _: usize, _: usize, _: usize, _: u32) {
    // Bit 2 is an allocation.
    if kind & 2 != 0 {
        ALLOCS.fetch_add(1, Relaxed);
        if unsafe { pthread_self() } == UI_THREAD.load(Relaxed) {
            UI_ALLOCS.fetch_add(1, Relaxed);
        }
    }
}

pub(crate) fn count_allocations() {
    UI_THREAD.store(unsafe { pthread_self() }, Relaxed);
    unsafe { malloc_logger = Some(count) };
}

pub(crate) struct Bench {
    pub(crate) rt: Runtime<State>,
    pub(crate) handle: rune::AppHandle<State>,
    pub(crate) scale: f32,
    /// The window's height in points.
    pub(crate) height: f32,
    /// When the next frame is due.
    pub(crate) due: Instant,
    pub(crate) peak_live: f64,
    pub(crate) peak_footprint: u64,
    pub(crate) _core_threads: tokio::runtime::Runtime,
}

/// The app on `scene`, on the home channel. Without `decode` it has no image cache yet, so every
/// picture stays a placeholder until [`Bench::decode`].
pub(crate) fn start(scene: &Scene, scale: f32, decode: bool) -> Bench {
    start_on(scene, scale, decode, None)
}

/// [`start`], with `slow` as the network and no disk cache: every picture is fetched.
pub(crate) fn start_on(scene: &Scene, scale: f32, decode: bool, slow: Option<SlowSource>) -> Bench {
    start_sized(scene, SIZE, scale, decode, slow)
}

pub(crate) fn start_sized(
    scene: &Scene,
    size: (f32, f32),
    scale: f32,
    decode: bool,
    slow: Option<SlowSource>,
) -> Bench {
    let core_threads = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .expect("tokio");
    let spec = AppSpec {
        on_key: Some(ui::on_key),
        poll: Some(ui::poll),
        fonts: rusty_slack::FONTS,
        families: ("Lato, Inter", "ui-monospace"),
        setup: decode.then_some(|s: &mut State, waker| s.setup(waker)),
        ..AppSpec::without_init("bench", size, ui::view)
    };
    let app = App::new(spec);
    let handle = app.handle();
    let core = {
        let _in = core_threads.enter();
        // A session client on a closed local port: every call fails at once, so core shows
        // what the cache has. Nothing here is a real credential.
        let client = slack_api::Client::new(
            slack_api::Session::new("not-a-token", "not-a-cookie"),
            "http://127.0.0.1:9/api/".parse().expect("url"),
            "bench",
        );
        let media = MediaOptions {
            cache_dir: slow.is_none().then(|| scene.media_dir()),
            clip_dir: Some(scene.dir().join("clips")),
            cache_cap_bytes: 1 << 32,
            ..MediaOptions::default()
        };
        let wake = handle.clone();
        let wake = move || {
            wake.update(|s: &mut State, tx| s.wake_refresh(tx, false));
        };
        let (store, tz) = (scene.store(), chrono_tz::Tz::UTC);
        match slow {
            Some(slow) => Core::start_in_runtime(store, slow, tz, media, wake),
            None => Core::start_in_runtime(store, client, tz, media, wake),
        }
    };
    let ui_handle = handle.clone();
    let rt = app
        .init(move || {
            let mut s = State::new(Some(ui_handle), None, chrono_tz::Tz::UTC);
            s.add_launched(vec![core], None);
            s
        })
        .headless_runtime(size, Env::new(true, scale));
    let mut b = Bench {
        rt,
        handle,
        scale,
        height: size.1,
        due: Instant::now(),
        peak_live: 0.0,
        peak_footprint: 0,
        _core_threads: core_threads,
    };
    b.rt.frame(0.0);
    b.open(HOME);
    b
}

impl Bench {
    /// One host frame: what woke the app, then the frame. Its UI thread CPU in ms.
    pub(crate) fn frame(&mut self) -> f64 {
        sleep_until(self.due);
        self.due = Instant::now() + Duration::from_secs_f64(DT);
        let t = ui_cpu();
        self.rt.drain_headless_handle_updates();
        self.rt.frame(DT);
        for id in self.rt.core_mut().take_after_presented() {
            self.rt
                .core_mut()
                .answer_after_presented(id, rune::PresentedOutcome::Presented(None));
        }
        let ms = ui_cpu() - t;
        self.peak_live = self.peak_live.max(live().1);
        self.peak_footprint = self.peak_footprint.max(usage().0);
        ms
    }

    pub(crate) fn frames(&mut self, n: usize) {
        for _ in 0..n {
            self.frame();
        }
    }

    /// Frames until the app is quiet and every picture asked for is decoded (or, with no image
    /// cache, asked for).
    pub(crate) fn settle_with(&mut self, decoded: bool) {
        let deadline = Instant::now() + Duration::from_secs(30);
        let (mut quiet, mut n) = (0, 0);
        while quiet < 10 || n < 30 || (decoded && !self.rt.state.images_settled()) {
            let commits = self.rt.stats.commits;
            self.frame();
            n += 1;
            // A GIF in view commits for ever: after two seconds only the pictures count.
            quiet = if self.rt.stats.commits == commits || n > 120 {
                quiet + 1
            } else {
                0
            };
            assert!(Instant::now() < deadline, "did not settle");
        }
    }

    pub(crate) fn settle(&mut self) {
        self.settle_with(true);
    }

    pub(crate) fn open(&mut self, id: &str) {
        self.rt.state.open_channel(id);
        // The open is a command: wait for core's view.
        let deadline = Instant::now() + Duration::from_secs(10);
        while self.rt.state.view_state().selected.as_deref() != Some(id) {
            assert!(Instant::now() < deadline, "{id} did not open");
            self.frame();
        }
        self.rt.invalidate();
        self.settle_with(false);
    }

    /// The message rows in the tree that reach into the window: (ts, height in points).
    pub(crate) fn rows(&self) -> Vec<(String, f32)> {
        let keys: HashSet<&str> = (self.rt.state.view_state().messages.iter())
            .map(|m| m.key())
            .collect();
        self.rt
            .elements()
            .into_iter()
            .filter_map(|e| {
                let [_, y, _, h] = e.rect;
                let key = e.key?;
                let shown = !e.exiting && y + h > 0.0 && y < self.height;
                (shown && keys.contains(key.as_str())).then_some((key, h))
            })
            .collect()
    }

    pub(crate) fn in_view(&self, ts: &str) -> bool {
        self.rows().iter().any(|(k, _)| k == ts)
    }

    pub(crate) fn oldest_loaded(&self) -> String {
        let messages = &self.rt.state.view_state().messages;
        messages.first().map(|m| m.ts.clone()).unwrap_or_default()
    }

    pub(crate) fn newest(&self) -> String {
        let messages = &self.rt.state.view_state().messages;
        messages.last().map(|m| m.ts.clone()).unwrap_or_default()
    }

    /// At the first message of the channel.
    pub(crate) fn at_top(&self) -> bool {
        let oldest = self.oldest_loaded();
        self.rt.state.view_state().messages.len() == MESSAGES && self.in_view(&oldest)
    }

    pub(crate) fn wheel(&mut self, dy: f32) {
        self.rt.wheel(800.0, 400.0, dy);
    }

    /// Core and the decoders as if the app had installed its image cache.
    pub(crate) fn decode(&mut self) {
        let handle = self.handle.clone();
        self.rt
            .state
            .set_image_cache(rune::ImageCache::new(std::sync::Arc::new(move || {
                handle.update(|s: &mut State, tx| s.wake_refresh(tx, false));
            })));
        self.rt.invalidate();
    }

    /// The handles held, how many of them no row in view draws, and their decoded bytes.
    pub(crate) fn held(&self, scene: &Scene) -> String {
        let (bytes, held) = self.rt.state.held_images();
        let shown: HashSet<&MediaKey> = self
            .rows()
            .iter()
            .filter_map(|(ts, _)| scene.rows.get(ts))
            .flatten()
            .collect();
        let decoded = held.iter().filter(|h| h.size.is_some()).count();
        let outside = held
            .iter()
            .filter(|h| h.size.is_some() && !shown.contains(&h.key))
            .count();
        format!(
            "{decoded} decoded ({outside} not in view), {:.1} MB of pixels",
            bytes as f64 / MB
        )
    }

    pub(crate) fn report(&mut self, scene: &Scene, what: &str) {
        let (footprint, lifetime, _) = usage();
        let (_, heap) = live();
        let encoded = self.rt.state.encoded_held(&scene.keys());
        println!(
            "{what}: footprint {:.1} MB (peak so far {:.1}), live heap {heap:.1} MB (peak in phase {:.1}), {}, core holds {:.1} MB encoded",
            footprint as f64 / MB,
            lifetime as f64 / MB,
            self.peak_live,
            self.held(scene),
            encoded as f64 / MB,
        );
        println!("  gauges MB: {}", gauges());
        self.peak_live = 0.0;
        dump_memory();
    }

    /// To the top of the channel and settled.
    pub(crate) fn scroll_to_top(&mut self) {
        for i in 0.. {
            assert!(i < 20_000, "no top");
            self.wheel(STEP * 2.0);
            self.frame();
            if i % 30 == 0 && self.at_top() {
                break;
            }
        }
        self.settle();
    }
}
