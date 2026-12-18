//! Rune UI only: draws `slack-core` view data and sends commands.

use rune::{App, AppSpec};
use rusty_slack::{system_tz, ui};
use slack_auth::{KeychainStore, SessionStore};
use slack_core::Source;

/// `RUSTY_SLACK_DEMO=1`: demo data. Else the first stored session. Else `None`: sign-in screen.
fn pick_source() -> Option<Source> {
    if std::env::var_os("RUSTY_SLACK_DEMO").is_some_and(|v| v == "1") {
        return Some(Source::Demo);
    }
    // Errors carry no secrets; a Keychain failure shows the sign-in screen.
    let sessions = KeychainStore::new().and_then(|s| s.load_all()).ok()?;
    sessions.into_iter().next().map(Source::Session)
}

fn main() {
    let app = App::new(AppSpec {
        on_key: Some(ui::on_key),
        ..AppSpec::without_init("Rusty Slack", (1200.0, 800.0), ui::view)
    });
    let handle = app.handle();
    app.init(move || ui::State::new(Some(handle), pick_source(), system_tz()))
        .run();
}
