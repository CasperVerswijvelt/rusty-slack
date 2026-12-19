//! How a run starts: demo or the real account, and the headless tooling guard.

use std::ffi::OsString;

/// Rune's headless flags (`--snap` and friends): they render without a window.
const HEADLESS_FLAGS: &[&str] = &[
    "--snap",
    "--tree",
    "--script",
    "--trace",
    "--strip",
    "--video",
    "--frames",
    "--html",
    "--desktop",
];

/// Whether this run uses generated demo data: `--demo`, or `RUSTY_SLACK_DEMO=1` (what
/// `scripts/run --demo` sets). A headless run without demo data is refused: it would read the
/// Keychain.
pub fn demo_selected(
    env: impl Fn(&str) -> Option<OsString>,
    args: &[String],
) -> Result<bool, String> {
    let demo =
        args.iter().any(|a| a == "--demo") || env("RUSTY_SLACK_DEMO").is_some_and(|v| v == "1");
    match args.iter().find(|a| HEADLESS_FLAGS.contains(&a.as_str())) {
        Some(flag) if !demo => Err(format!(
            "{flag} runs on demo data only: add --demo (or RUSTY_SLACK_DEMO=1). It never reads the Keychain."
        )),
        _ => Ok(demo),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env(demo: Option<&'static str>) -> impl Fn(&str) -> Option<OsString> {
        move |k| {
            (k == "RUSTY_SLACK_DEMO")
                .then(|| demo.map(OsString::from))
                .flatten()
        }
    }
    fn args(a: &[&str]) -> Vec<String> {
        std::iter::once("rusty-slack")
            .chain(a.iter().copied())
            .map(String::from)
            .collect()
    }

    #[test]
    fn demo_by_flag_or_env() {
        assert_eq!(demo_selected(env(None), &args(&["--demo"])), Ok(true));
        assert_eq!(demo_selected(env(Some("1")), &args(&[])), Ok(true));
        assert_eq!(demo_selected(env(Some("0")), &args(&[])), Ok(false));
        assert_eq!(demo_selected(env(None), &args(&[])), Ok(false));
    }

    #[test]
    fn headless_run_needs_demo() {
        let snap = ["--snap", "a.png", "--settle"];
        assert!(
            demo_selected(env(None), &args(&snap))
                .unwrap_err()
                .contains("--snap")
        );
        assert!(demo_selected(env(Some("0")), &args(&["--tree"])).is_err());
        assert_eq!(demo_selected(env(Some("1")), &args(&snap)), Ok(true));
        let flagged = ["--demo", "--snap", "a.png"];
        assert_eq!(demo_selected(env(None), &args(&flagged)), Ok(true));
    }
}
