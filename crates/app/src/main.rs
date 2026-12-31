//! Rune UI only: draws `slack-core` view data and sends commands.

// A release build on Windows is a GUI program: without this it opens a console window.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use rune::{App, AppSpec, WindowSpec};
use rusty_slack::{
    badge, lifecycle, login, microphone, notify, sound, startup, system_tz, tray, ui,
};
use slack_auth::KeychainStore;
use slack_core::{Settings, UiFont, UpdateChecker};
use std::cell::Cell;

fn main() {
    // Before anything else: a PDF is drawn by this program started again, with none of the below.
    slack_core::pdf_child_entry();
    let args = std::env::args().collect::<Vec<_>>();
    let mode = match startup::run_mode(|k| std::env::var_os(k), &args) {
        Ok(mode) => mode,
        Err(e) => {
            eprintln!("rusty-slack: {e}");
            std::process::exit(2);
        }
    };
    let demo = mode.demo;
    #[cfg(target_os = "linux")]
    rusty_slack::linux::identify();
    // Windows: the title bar, the taskbar and Alt+Tab (the exe has no icon). Linux: where no
    // installed desktop entry has the app id. The Mac's comes from the bundle.
    if !cfg!(target_os = "macos")
        && !mode.headless
        && let Err(e) = rune::set_app_icon(include_bytes!("../assets/icon-512.png").as_slice())
    {
        eprintln!("rusty-slack: {e}");
    }
    // Simulated demo events: on unless "0".
    let live = std::env::var_os("RUSTY_SLACK_DEMO_LIVE").is_none_or(|v| v != "0");
    // A second launch shows the running app instead (never in a demo, a snap or a test).
    if lifecycle::real_shell_allowed(|k| std::env::var_os(k), mode)
        && !rune::single_instance(rusty_slack::INSTANCE_LOCK)
    {
        return;
    }
    #[cfg(target_os = "macos")]
    if rusty_slack::old_copy::gives_way(
        lifecycle::real_shell_allowed(|k| std::env::var_os(k), mode),
        std::env::current_exe().is_ok_and(|p| p.to_string_lossy().contains(".app/Contents/MacOS/")),
        rusty_slack::old_copy::old_copy_running,
    ) {
        rusty_slack::old_copy::warn();
        return;
    }
    let budget = Cell::new(startup::SettleBudget::new(ui::motion::Motion::SNAP_SETTLE));
    // Started at login on Windows or Linux: no window until the tray or the person asks.
    let background = startup::background_start(std::env::consts::OS, &args, mode);
    // Read here so the first frame is in the chosen font and the window where it was; the demo
    // keeps the app's and reads nothing.
    let saved = match slack_auth::data_dir() {
        Ok(dir) if !demo => Some(Settings::load(&dir)),
        _ => None,
    };
    let font = saved.as_ref().map_or_else(UiFont::default, |s| s.font);
    let remembers = startup::remembers_window(mode);
    let zoom = saved.as_ref().map_or(100, |s| s.zoom_percent);
    let window = saved.and_then(|s| s.window).filter(|_| remembers);
    // Off macOS only the size comes back, not the place.
    let wanted = window
        .filter(|_| !cfg!(target_os = "macos"))
        .map_or((1200.0, 800.0), |w| w.points((0.0, 0.0)));
    // Snaps keep `App::run`, as on macOS: their screen is made up.
    let fits_screen = !cfg!(target_os = "macos") && !mode.headless;
    // Closing the window keeps the app running (`ui::on_close_request` quits when it must) and
    // frees the graphics memory until it is brought back.
    let build = move |size: (f32, f32), min: (f32, f32)| {
        let app = App::new(AppSpec {
            on_key: Some(ui::on_key),
            poll: Some(ui::poll),
            // Lato (OFL, `assets/fonts/OFL.txt`) is the UI font unless the system's was chosen;
            // glyphs it lacks (emoji, CJK) fall back to Rune's bundled Inter and the system fonts.
            fonts: rusty_slack::FONTS,
            families: ui::font_families(font),
            setup: Some(|s: &mut ui::State, waker| s.setup(waker)),
            min_size: Some(min),
            ..AppSpec::without_init(slack_core::APP_NAME, size, ui::view)
        })
        .keep_running()
        .release_gpu_when_closed()
        .on_close_request(ui::on_close_request)
        .on_close(ui::on_close)
        .on_reopen(ui::on_reopen)
        .on_window(|w| {
            ui::on_window(w);
            badge::window_created(w);
        })
        .on_window_released(badge::window_released)
        .turn_scope_with_key(ui::enter_window, ui::leave_window);
        // Off macOS our bar is the title bar, with Rune's window buttons on it.
        let app = match ui::theme::titlebar(std::env::consts::OS) {
            Some(bar) => app.titlebar(bar),
            None => app,
        };
        let app = match window {
            // Rune drops a place no connected screen shows.
            Some(w) if cfg!(target_os = "macos") => app.window_placement(ui::placement_of(w)),
            Some(w) => app.maximized(w.maximized).full_screen(w.full_screen),
            None => app,
        };
        let app = if background { app.windowless() } else { app };
        #[cfg(target_os = "macos")]
        let app = ui::menu_bar_items(&slack_core::MenuBarState::START)
            .into_iter()
            .fold(app, |app, item| app.menu_item(item));
        let handle = Some(app.handle());
        // Not in a tooling run, which ends by itself and a test or script may stop as it likes.
        #[cfg(target_os = "linux")]
        if !mode.headless {
            rusty_slack::linux::quit_on_signals(app.handle());
        }
        // A status item is made on the main thread once AppKit runs: here, not in `init`.
        let ready = app.handle();
        let app = app.on_ready(move |_| ready.update(|s: &mut ui::State, _| s.tray_ready()));
        // `init` waits on no Keychain or cache: those run on Core's thread. It reads only the small
        // settings file.
        app.init(move || {
            let tz = system_tz();
            let tray_handle = handle.clone();
            // The only place the real notifier can be built (never in tests or under Claude Code).
            let notifier = notify::notifier_for(|k| std::env::var_os(k), mode, handle.clone());
            // The only place the real microphone can come from.
            let devices = microphone::devices_for(|k| std::env::var_os(k), mode, handle.is_some());
            let mut state = match KeychainStore::new() {
                _ if demo => ui::State::demo(handle, live, tz, ui::demo_downloads(mode)),
                Ok(store) => ui::State::launch(
                    handle,
                    store.data_dir().to_path_buf(),
                    store,
                    tz,
                    background,
                ),
                // No data directory: the sign-in screen.
                Err(_) => ui::State::new(handle, None, tz),
            };
            // Without them a demo keeps its fake ones and a real account records nothing.
            // `demo_devices` is for snaps, and only in the demo.
            let devices =
                devices.or_else(|| microphone::demo_devices(|k| std::env::var_os(k), mode));
            if let Some(devices) = devices {
                state.set_devices(devices);
            }
            if demo {
                state.demo_looked_files();
            }
            // Demo only (a snap of a channel other than the first): `RUSTY_SLACK_DEMO_OPEN=<id>`.
            if let Some(id) = std::env::var("RUSTY_SLACK_DEMO_OPEN").ok().filter(|_| demo) {
                state.open_channel(&id);
            }
            // Demo only: `RUSTY_SLACK_DEMO_WINDOW=<id>` opens a conversation in its own window too, for
            // `--snap <file> --window conversation-1`.
            if let Some(id) = std::env::var("RUSTY_SLACK_DEMO_WINDOW")
                .ok()
                .filter(|_| demo)
            {
                state.demo_window(&id);
            }
            // Demo only (snaps): `RUSTY_SLACK_FORCE_CONTRAST=1` draws with Increase Contrast on.
            if demo && std::env::var_os("RUSTY_SLACK_FORCE_CONTRAST").is_some_and(|v| v == "1") {
                state.force_increased_contrast();
            }
            // Demo only: `RUSTY_SLACK_DEMO_UPDATE=<version>` shows the update notice, no network.
            if let Some(version) = std::env::var("RUSTY_SLACK_DEMO_UPDATE")
                .ok()
                .filter(|_| demo)
            {
                state.set_update_checker(UpdateChecker::fixed(slack_core::UpdateNotice {
                    version,
                    url: "https://github.com/CasperVerswijvelt/rusty-slack/releases".into(),
                }));
            }
            if remembers {
                state.remember_window(window);
            }
            if fits_screen {
                state.fit_first_placement();
            }
            state.set_notifier(notifier);
            // The only place our sounds can reach the speakers from.
            state.set_sound_player(sound::player_for(|k| std::env::var_os(k), mode));
            // The only place the real login item can come from.
            state.set_login_items(login::items_for(|k| std::env::var_os(k), mode));
            // The real badge only in a run a person started (never the demo, a snap or a test).
            state.set_badge_sink(badge::badge_for(|k| std::env::var_os(k), mode));
            state.set_tray_sink(tray::sink_for(|k| std::env::var_os(k), mode, tray_handle));
            if background {
                state.start_in_background();
            }
            // Only with an account: never on the sign-in screen, in the demo or when turned off.
            if !demo
                && state.has_workspace()
                && std::env::var_os("RUSTY_SLACK_NO_UPDATE_CHECK").is_none()
            {
                state.set_update_checker(UpdateChecker::github(env!("CARGO_PKG_VERSION")));
            }
            state
        })
        .on_visibility(ui::on_visibility)
        .on_placement(ui::on_placement)
        .on_power(ui::on_power)
        // Drafts still waiting out their delay are written before the app exits. Rune skips the
        // cleanup hook on a session end, so `on_quit` flushes too (each wait is bounded by core).
        .on_quit_request_with_reason(ui::on_quit_request)
        .on_quit(ui::on_quit)
        .on_quit_cleanup(
            ui::motion::Motion::QUIT_CLEANUP,
            |s: &mut ui::State, cleanup, _| {
                s.flush_drafts();
                s.remove_demo_media();
                cleanup.finish();
            },
        )
        // `--snap` waits for the visible avatars and previews, the saved set and the loads the shell
        // draws from. At its own limit rune would capture the half-loaded window and exit 0, so the
        // run fails here first, at the first frame that hangs.
        .settle_ready(
            ui::motion::Motion::SNAP_SETTLE.saturating_mul(2),
            move |s: &ui::State| {
                let ready = s.shell_settled();
                let mut left = budget.get();
                if left.over(ready, std::time::Instant::now()) {
                    eprintln!(
                        "rusty-slack: --settle timed out, {} is incomplete",
                        startup::capture_name(&args)
                    );
                    std::process::exit(1);
                }
                budget.set(left);
                ready
            },
        )
    };
    if !fits_screen {
        let (size, min) = slack_core::start_size(wanted, 1.0, None);
        return build(size, min).run();
    }
    // Made here to know the screen: the first window already fits it, at the saved zoom's minimum.
    rune::run_windows(move |displays| {
        let display = displays.iter().find(|d| d.primary).or(displays.first());
        let screen = display.map(|d| slack_core::screen_points(d.work_area().1, d.scale));
        let zoom = slack_core::zoom_factor(zoom, 1.0);
        let (size, min) = slack_core::start_size(wanted, zoom, screen);
        // Centred, so it lies on the screen whole (Wayland places it itself).
        [WindowSpec::from_app("main", build(size, min).centered())]
    });
}
