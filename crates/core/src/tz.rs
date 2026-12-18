//! The local time zone.

use chrono_tz::Tz;
use std::path::Path;

/// The system zone: `TZ`, else the `/etc/localtime` link target, else UTC.
pub fn system_tz() -> Tz {
    let env = std::env::var("TZ").ok();
    let link = std::fs::read_link("/etc/localtime").ok();
    tz_from(env.as_deref(), link.as_deref())
}

/// `env_tz` (a leading `:` allowed), else the zone named after `zoneinfo/`
/// in `localtime_link`, else UTC. An unknown name falls through.
pub fn tz_from(env_tz: Option<&str>, localtime_link: Option<&Path>) -> Tz {
    let from_env = env_tz.and_then(|z| z.trim_start_matches(':').parse().ok());
    let from_link = || {
        let target = localtime_link?.to_string_lossy();
        target.split_once("zoneinfo/")?.1.parse().ok()
    };
    from_env.or_else(from_link).unwrap_or(Tz::UTC)
}
