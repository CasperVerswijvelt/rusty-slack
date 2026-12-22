//! Rune UI only: draws `slack-core` view data and sends commands.

// A release build on Windows is a GUI program: without this it opens a console window.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use rune::{App, AppSpec};
use rusty_slack::{notify, startup, system_tz, ui};
use slack_auth::KeychainStore;
use slack_core::UpdateChecker;

fn main() {
    let mode = match startup::run_mode(
        |k| std::env::var_os(k),
        &std::env::args().collect::<Vec<_>>(),
    ) {
        Ok(mode) => mode,
        Err(e) => {
            eprintln!("rusty-slack: {e}");
            std::process::exit(2);
        }
    };
    let demo = mode.demo;
    #[cfg(target_os = "linux")]
    if !rusty_slack::linux::start(mode) {
        return;
    }
    // Simulated demo events: on unless "0".
    let live = std::env::var_os("RUSTY_SLACK_DEMO_LIVE").is_none_or(|v| v != "0");
    let app = App::new(AppSpec {
        on_key: Some(ui::on_key),
        poll: Some(ui::poll),
        // Lato (OFL, `assets/fonts/OFL.txt`) is the UI font; glyphs it lacks (emoji, CJK) fall
        // back to Rune's bundled Inter and the system fonts.
        fonts: &[
            include_bytes!("../assets/fonts/Lato-Regular.ttf"),
            include_bytes!("../assets/fonts/Lato-Bold.ttf"),
            include_bytes!("../assets/fonts/Lato-Italic.ttf"),
            include_bytes!("../assets/fonts/Lato-BoldItalic.ttf"),
        ],
        families: ("Lato, Inter", "ui-monospace"),
        setup: Some(|s: &mut ui::State, waker| s.setup(waker)),
        min_size: Some(ui::theme::MIN_WINDOW),
        ..AppSpec::without_init(slack_core::APP_NAME, (1200.0, 800.0), ui::view)
    });
    let handle = Some(app.handle());
    // `init` waits on no Keychain or cache: those run on Core's thread. It reads only the small
    // settings file, and on Linux registers the tray icon on the session bus.
    app.init(move || {
        let tz = system_tz();
        // The only place the real notifier can be built (never in tests or under Claude Code).
        let notifier = notify::notifier_for(|k| std::env::var_os(k), mode, handle.clone());
        #[cfg(target_os = "linux")]
        let tray = handle
            .clone()
            .filter(|_| !mode.headless)
            .and_then(rusty_slack::linux::tray);
        let mut state = match KeychainStore::new() {
            _ if demo => ui::State::demo(handle, live, tz, ui::demo_downloads(mode)),
            Ok(store) => ui::State::launch(handle, store.data_dir().to_path_buf(), store, tz),
            // No data directory: the sign-in screen.
            Err(_) => ui::State::new(handle, None, tz),
        };
        // Demo only (a snap of a channel other than the first): `RUSTY_SLACK_DEMO_OPEN=<id>`.
        if let Some(id) = std::env::var("RUSTY_SLACK_DEMO_OPEN").ok().filter(|_| demo) {
            state.open_channel(&id);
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
        state.set_notifier(notifier);
        #[cfg(target_os = "linux")]
        state.set_tray(tray);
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
    .on_window(ui::on_window)
    .on_placement(ui::on_placement)
    .on_close_request(ui::on_close_request)
    // Drafts still waiting out their delay are written before the app exits. Rune skips the
    // cleanup hook on a session end, so `on_quit` flushes too (each wait is bounded by core).
    .on_quit(|s: &mut ui::State, _| s.flush_drafts())
    .on_quit_cleanup(
        ui::motion::Motion::QUIT_CLEANUP,
        |s: &mut ui::State, cleanup, _| {
            s.flush_drafts();
            cleanup.finish();
        },
    )
    // `--snap` waits for the visible avatars and previews, the saved set and the loads the shell
    // draws from. At the limit rune says on stderr that the settle timed out.
    .settle_ready(ui::motion::Motion::SNAP_SETTLE, |s: &ui::State| {
        s.shell_settled()
    })
    .run();
}
