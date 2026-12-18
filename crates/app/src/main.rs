//! Rune UI only: draws `slack-core` view data and sends commands.

mod ui;

use chrono_tz::Tz;
use rune::{App, AppSpec};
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

/// The system zone: `TZ`, else the `/etc/localtime` link target, else UTC.
pub fn system_tz() -> Tz {
    let from_env = std::env::var("TZ")
        .ok()
        .and_then(|z| z.trim_start_matches(':').parse().ok());
    let from_link = || {
        let target = std::fs::read_link("/etc/localtime").ok()?;
        let target = target.to_string_lossy();
        target.split_once("zoneinfo/")?.1.parse().ok()
    };
    from_env.or_else(from_link).unwrap_or(Tz::UTC)
}

fn main() {
    let app = App::new(AppSpec::without_init(
        "rusty-slack",
        (1200.0, 800.0),
        ui::view,
    ));
    let handle = app.handle();
    app.init(move || ui::State::new(handle, pick_source(), system_tz()))
        .run();
}
