//! Rune UI only: draws `slack-core` view data and sends commands.

use rune::{App, AppSpec};
use rusty_slack::{notify, startup, system_tz, ui};
use slack_auth::KeychainStore;
use slack_core::Source;

fn main() {
    let demo = match startup::demo_selected(
        |k| std::env::var_os(k),
        &std::env::args().collect::<Vec<_>>(),
    ) {
        Ok(demo) => demo,
        Err(e) => {
            eprintln!("rusty-slack: {e}");
            std::process::exit(2);
        }
    };
    // Simulated demo events: on unless "0".
    let live = std::env::var_os("RUSTY_SLACK_DEMO_LIVE").is_none_or(|v| v != "0");
    let app = App::new(AppSpec {
        on_key: Some(ui::on_key),
        setup: Some(|s: &mut ui::State, waker| s.setup(waker)),
        ..AppSpec::without_init("Rusty Slack", (1200.0, 800.0), ui::view)
    });
    let handle = Some(app.handle());
    // `init` waits on no Keychain or cache: those run on Core's thread. It reads only the small
    // settings file.
    app.init(move || {
        let tz = system_tz();
        // The only place the real notifier can be built (never in tests or under Claude Code).
        let args: Vec<String> = std::env::args().collect();
        let notifier = notify::notifier_for(|k| std::env::var_os(k), &args, handle.clone());
        let mut state = match KeychainStore::new() {
            _ if demo => ui::State::with_downloads(
                handle,
                Some(Source::Demo { live }),
                tz,
                ui::demo_downloads(),
            ),
            Ok(store) => ui::State::launch(handle, store.data_dir().to_path_buf(), store, tz),
            // No data directory: the sign-in screen.
            Err(_) => ui::State::new(handle, None, tz),
        };
        state.set_notifier(notifier);
        state
    })
    .on_visibility(ui::on_visibility)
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
    // `--snap` waits for the visible avatars and previews.
    .settle_ready(ui::motion::Motion::SNAP_SETTLE, |s: &ui::State| {
        s.images_settled()
    })
    .run();
}
