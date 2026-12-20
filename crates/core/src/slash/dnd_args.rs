//! The arguments of `/dnd` this client understands; anything else goes to Slack.

/// What `/dnd <args>` asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DndArg {
    Minutes(u32),
    Off,
}

/// The longest pause `/dnd` takes here, in minutes (one day, as the pause menu's longest).
const MAX_MINUTES: u32 = 24 * 60;

/// `30`, `30 minutes`, `for 15 mins`, `1 hour`, `2 hours` and `off`. Other forms (`until 5pm`,
/// `1.5 hours`, no argument) are `None`: Slack's server reads those.
pub fn dnd_minutes(args: &str) -> Option<DndArg> {
    let lower = args.trim().to_lowercase();
    let arg = lower.strip_prefix("for ").unwrap_or(&lower).trim();
    if arg == "off" {
        return Some(DndArg::Off);
    }
    let digits = arg.find(|c: char| !c.is_ascii_digit()).unwrap_or(arg.len());
    let n: u32 = arg[..digits].parse().ok()?;
    let per = match arg[digits..].trim() {
        "" | "m" | "min" | "mins" | "minute" | "minutes" => 1,
        "h" | "hr" | "hrs" | "hour" | "hours" => 60,
        _ => return None,
    };
    let minutes = n.checked_mul(per)?;
    (1..=MAX_MINUTES)
        .contains(&minutes)
        .then_some(DndArg::Minutes(minutes))
}
