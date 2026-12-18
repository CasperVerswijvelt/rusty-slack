//! Rune UI only: draws `slack-core` view data and sends commands.

pub mod ui;

use chrono_tz::Tz;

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
