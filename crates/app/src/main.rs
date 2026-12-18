//! Rune UI only: draws `slack-core` view data and sends commands.

use rune::{App, AppSpec};
use rusty_slack::{system_tz, ui};
use slack_auth::KeychainStore;
use slack_core::Source;
use std::time::Duration;

fn main() {
    let demo = std::env::var_os("RUSTY_SLACK_DEMO").is_some_and(|v| v == "1");
    // Simulated demo events: on unless "0".
    let live = std::env::var_os("RUSTY_SLACK_DEMO_LIVE").is_none_or(|v| v != "0");
    let app = App::new(AppSpec {
        on_key: Some(ui::on_key),
        setup: Some(|s: &mut ui::State, waker| s.setup(waker)),
        ..AppSpec::without_init("Rusty Slack", (1200.0, 800.0), ui::view)
    });
    let handle = Some(app.handle());
    // `init` never waits on I/O: the Keychain read and the cache open run on Core's thread.
    app.init(move || {
        let tz = system_tz();
        match KeychainStore::new() {
            _ if demo => ui::State::with_downloads(
                handle,
                Some(Source::Demo { live }),
                tz,
                ui::demo_downloads(),
            ),
            Ok(store) => ui::State::launch(handle, store.data_dir().to_path_buf(), store, tz),
            // No data directory: the sign-in screen.
            Err(_) => ui::State::new(handle, None, tz),
        }
    })
    .on_visibility(ui::on_visibility)
    // Drafts still waiting out their delay are written before the app exits.
    .on_quit_cleanup(Duration::from_secs(3), |s: &mut ui::State, cleanup, _| {
        s.flush_drafts();
        cleanup.finish();
    })
    // `--snap` waits for the visible avatars and previews.
    .settle_ready(ui::motion::Motion::SNAP_SETTLE, |s: &ui::State| {
        s.images_settled()
    })
    .run();
}
