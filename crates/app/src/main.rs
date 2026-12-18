//! Rune UI only: draws `slack-core` view data and sends commands.

use rune::{App, AppSpec};
use rusty_slack::{system_tz, ui};
use slack_auth::KeychainStore;
use slack_core::Source;

fn main() {
    let demo = std::env::var_os("RUSTY_SLACK_DEMO").is_some_and(|v| v == "1");
    let app = App::new(AppSpec {
        on_key: Some(ui::on_key),
        ..AppSpec::without_init("Rusty Slack", (1200.0, 800.0), ui::view)
    });
    let handle = Some(app.handle());
    // `init` never waits on I/O: the Keychain read and the cache open run on Core's thread.
    app.init(move || {
        let tz = system_tz();
        match KeychainStore::new() {
            _ if demo => ui::State::new(handle, Some(Source::Demo), tz),
            Ok(store) => ui::State::launch(handle, store.data_dir().to_path_buf(), store, tz),
            // No data directory: the sign-in screen.
            Err(_) => ui::State::new(handle, None, tz),
        }
    })
    .run();
}
