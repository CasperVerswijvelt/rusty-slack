//! How a run starts: demo or the real account, and the headless tooling guard.

use std::ffi::OsString;
use std::time::{Duration, Instant};

/// How long a `--settle` capture may wait for its loads, all its frames together.
#[derive(Clone, Copy)]
pub struct SettleBudget {
    limit: Duration,
    spent: Duration,
    /// The last look that found a load missing.
    waiting: Option<Instant>,
}

impl SettleBudget {
    pub const fn new(limit: Duration) -> Self {
        Self {
            limit,
            spent: Duration::ZERO,
            waiting: None,
        }
    }

    /// Takes one look at the loads, `ready` when all are in. True once the waiting reached the
    /// limit: something hangs.
    pub fn over(&mut self, ready: bool, now: Instant) -> bool {
        if let Some(last) = self.waiting.take() {
            self.spent += now.saturating_duration_since(last);
        }
        self.waiting = (!ready).then_some(now);
        !ready && self.spent >= self.limit
    }
}

/// In the login item of Windows and Linux: start with the window closed.
pub const BACKGROUND_ARG: &str = "--background";

/// Whether this run starts with its window closed. macOS passes a login item no arguments, and a
/// demo or a headless run always has its window.
pub fn background_start(os: &str, args: &[String], mode: RunMode) -> bool {
    os != "macos" && !mode.demo && !mode.headless && args.iter().any(|a| a == BACKGROUND_ARG)
}

/// The picture or folder a headless run writes, for its error message.
pub fn capture_name(args: &[String]) -> &str {
    let flags = ["--snap", "--out", "--video", "--strip"];
    args.iter()
        .skip_while(|a| !flags.contains(&a.as_str()))
        .nth(1)
        .map_or("the capture", String::as_str)
}

/// Every flag Rune's tooling parser reads (`rune-host/src/app/flags.rs` at the pinned rev,
/// including the `hot` ones), plus its `-h` alias. A test checks it against `rune::tooling::flags()`.
/// A run with any of them is headless or drives the app from outside: demo data only.
const TOOLING_FLAGS: &[&str] = &[
    "--hot",
    "--snap-on-patch",
    "--hot-control",
    "--snap",
    "--plan",
    "--scene",
    "--stage-only",
    "--seekable",
    "--video-fps",
    "--until-idle",
    "--max-duration",
    "--clip-out",
    "--json",
    "--list-stories",
    "--inspect-socket",
    "--inspect-background",
    "--list-scenes",
    "--playground",
    "--variant",
    "--whole-window",
    "--settle",
    "--at",
    "--size",
    "--stage",
    "--scale",
    "--theme",
    "--prefer",
    "--text-scale",
    "--scroll-bars",
    "--font-smoothing",
    "--script",
    "--frames",
    "--start",
    "--fps",
    "--shutter",
    "--out",
    "--video",
    "--codec",
    "--prores",
    "--crf",
    "--bitrate",
    "--duration",
    "--keys",
    "--keys-theme",
    "--pointer",
    "--desktop",
    "--strip",
    "--crop",
    "--every",
    "--cols",
    "--tree",
    "--tree-at",
    "--html",
    "--html-widths",
    "--html-template",
    "--trace",
    "--trace-all",
    "--native",
    "--realtime",
    "--window-script",
    "--first-pixels",
    "--window",
    "--list-windows",
    "--chrome",
    "--cpu-boot",
    "--cpu-boot-threads",
    "--help",
    "-h",
];

/// Those of [`TOOLING_FLAGS`] that take a file or folder. Rune takes the next argument as it is,
/// so `--snap --settle` would write a file called `--settle`.
const FILE_FLAGS: &[&str] = &[
    "--snap",
    "--snap-on-patch",
    "--hot-control",
    "--plan",
    "--clip-out",
    "--inspect-socket",
    "--script",
    "--out",
    "--video",
    "--desktop",
    "--strip",
    "--tree",
    "--html",
    "--html-template",
    "--trace",
    "--window-script",
    "--cpu-boot",
];

/// Environment variables Rune's tooling reads to open its inspect socket.
pub(crate) const INSPECT_ENV: &[&str] = &["RUNE_INSPECT_SOCKET", "RUNE_INSPECT_BACKGROUND"];

/// Whether this build parses Rune's tooling flags: debug builds, and release builds with the
/// `snap` feature. Without it Rune ignores them and would open a window.
const TOOLING_BUILT: bool = cfg!(any(debug_assertions, feature = "snap"));

/// How this run starts, decided once in `main` and passed down.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RunMode {
    /// Generated demo data instead of the real account.
    pub demo: bool,
    /// A Rune tooling run (`--snap` and friends): no real settings, notifications or downloads.
    pub headless: bool,
}

/// Whether the window's place is read at launch and written back: the real app only, never a
/// demo or a tooling run.
pub fn remembers_window(mode: RunMode) -> bool {
    !mode.demo && !mode.headless
}

/// The run mode from the environment and arguments: demo is `--demo` or `RUSTY_SLACK_DEMO=1`.
/// Tooling flags and `RUNE_INSPECT_*` variables are refused without demo data (a socket could
/// drive a signed-in session, a snap would read the Keychain), in every build.
pub fn run_mode(
    env: impl Fn(&str) -> Option<OsString>,
    args: &[String],
) -> Result<RunMode, String> {
    run_mode_for(env, args, TOOLING_BUILT)
}

fn run_mode_for(
    env: impl Fn(&str) -> Option<OsString>,
    args: &[String],
    tooling_built: bool,
) -> Result<RunMode, String> {
    let demo =
        args.iter().any(|a| a == "--demo") || env("RUSTY_SLACK_DEMO").is_some_and(|v| v == "1");
    let flag = args.iter().find(|a| TOOLING_FLAGS.contains(&a.as_str()));
    let inspect_env = INSPECT_ENV.iter().find(|k| env(k).is_some());
    if !demo && let Some(what) = flag.map(String::as_str).or(inspect_env.copied()) {
        return Err(format!(
            "{what} runs on demo data only: add --demo (or RUSTY_SLACK_DEMO=1). It never reads the Keychain."
        ));
    }
    if let Some(flag) = flag
        && !tooling_built
    {
        return Err(format!(
            "{flag} needs a build with the `snap` feature: cargo build --release -p rusty-slack --features snap"
        ));
    }
    let mut pairs = args.iter().enumerate();
    let bare = pairs.find(|(i, a)| {
        let value = args.get(i + 1);
        FILE_FLAGS.contains(&a.as_str()) && value.is_none_or(|v| v.starts_with("--"))
    });
    if let Some((_, flag)) = bare {
        return Err(format!("{flag} needs a file name after it."));
    }
    Ok(RunMode {
        demo,
        headless: flag.is_some(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::motion::Motion;

    fn env(demo: Option<&'static str>) -> impl Fn(&str) -> Option<OsString> {
        move |k| {
            (k == "RUSTY_SLACK_DEMO")
                .then(|| demo.map(OsString::from))
                .flatten()
        }
    }
    fn env_with(key: &'static str) -> impl Fn(&str) -> Option<OsString> {
        move |k| (k == key).then(|| OsString::from("/tmp/x.sock"))
    }
    fn demo_selected(
        env: impl Fn(&str) -> Option<OsString>,
        args: &[String],
    ) -> Result<bool, String> {
        run_mode_for(env, args, true).map(|m| m.demo)
    }
    fn args(a: &[&str]) -> Vec<String> {
        std::iter::once("rusty-slack")
            .chain(a.iter().copied())
            .map(String::from)
            .collect()
    }

    #[test]
    fn settle_budget_counts_the_waiting_of_all_frames() {
        let (unit, start) = (Motion::MEDIUM, Instant::now());
        let mut budget = SettleBudget::new(unit * 3);
        assert!(!budget.over(false, start));
        assert!(!budget.over(true, start + unit * 2));
        // The time between two waits is not waiting.
        assert!(!budget.over(false, start + unit * 20));
        assert!(!budget.over(false, start + unit * 20 + unit / 2));
        assert!(budget.over(false, start + unit * 21));
    }

    #[test]
    fn a_timed_out_capture_names_its_picture() {
        let snap = args(&["--snap", "a.png", "--settle"]);
        assert_eq!(capture_name(&snap), "a.png");
        let frames = args(&["--script", "s.json", "--out", "dir"]);
        assert_eq!(capture_name(&frames), "dir");
        assert_eq!(capture_name(&args(&["--tree"])), "the capture");
    }

    #[test]
    fn only_the_real_app_remembers_its_window() {
        let mode = |demo, headless| RunMode { demo, headless };
        assert!(remembers_window(mode(false, false)));
        assert!(!remembers_window(mode(true, false)));
        assert!(!remembers_window(mode(true, true)));
        assert!(!remembers_window(mode(false, true)));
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

    #[test]
    fn a_file_flag_without_its_file_name_is_refused() {
        for bare in [
            &["--snap"][..],
            &["--snap", "--settle"],
            &["--tree", "--window"],
        ] {
            let a = args(&[&["--demo"], bare].concat());
            let err = demo_selected(env(None), &a).unwrap_err();
            assert!(err.contains(bare[0]), "{err}");
        }
        let named = args(&["--demo", "--snap", "-a.png", "--settle"]);
        assert_eq!(demo_selected(env(None), &named), Ok(true));
    }

    #[test]
    fn inspect_socket_needs_demo() {
        let a = args(&["--inspect-socket", "x.sock"]);
        assert!(
            demo_selected(env(None), &a)
                .unwrap_err()
                .contains("--inspect-socket")
        );
        assert!(demo_selected(env(None), &args(&["--inspect-background"])).is_err());
        let with_demo = args(&["--demo", "--inspect-socket", "x.sock"]);
        assert_eq!(demo_selected(env(None), &with_demo), Ok(true));
    }

    #[test]
    fn inspect_env_needs_demo() {
        for key in INSPECT_ENV {
            let err = demo_selected(env_with(key), &args(&[])).unwrap_err();
            assert!(err.contains(key));
            let both = |k: &str| (k == *key || k == "RUSTY_SLACK_DEMO").then(|| "1".into());
            assert_eq!(demo_selected(both, &args(&[])), Ok(true));
        }
    }

    #[test]
    fn window_script_needs_demo() {
        let a = args(&["--window-script", "s.json"]);
        assert!(
            demo_selected(env(None), &a)
                .unwrap_err()
                .contains("--window-script")
        );
        for flag in ["--realtime", "--native", "--playground", "-h"] {
            assert!(demo_selected(env(None), &args(&[flag])).is_err(), "{flag}");
        }
    }

    #[test]
    fn tooling_flags_cover_rune() {
        // Some file flags are of features this build lacks: known here, and Rune's take a value.
        for file in FILE_FLAGS {
            assert!(TOOLING_FLAGS.contains(file), "{file}");
            let mut rune = rune::tooling::flags().iter();
            let switch = rune.any(|f| f.name == *file && f.value == rune::tooling::FlagValue::None);
            assert!(!switch, "{file} takes no value");
        }
        for f in rune::tooling::flags() {
            assert!(TOOLING_FLAGS.contains(&f.name), "{}", f.name);
            if let Some(short) = f.short {
                assert!(TOOLING_FLAGS.contains(&short), "{short}");
            }
        }
    }

    #[test]
    fn release_without_snap_feature_refuses_tooling() {
        let a = args(&["--demo", "--snap", "a.png"]);
        let err = run_mode_for(env(None), &a, false).unwrap_err();
        assert!(err.contains("`snap` feature"));
        assert!(run_mode_for(env(None), &args(&["--demo"]), false).is_ok());
    }

    #[test]
    fn a_background_start_is_for_real_windows_and_linux_runs() {
        let real = RunMode {
            demo: false,
            headless: false,
        };
        let asked = args(&["--background"]);
        for os in ["linux", "windows"] {
            assert!(background_start(os, &asked, real));
            assert!(!background_start(os, &args(&[]), real));
        }
        assert!(!background_start("macos", &asked, real));
        let demo = RunMode { demo: true, ..real };
        assert!(!background_start("linux", &asked, demo));
        let headless = RunMode {
            headless: true,
            ..real
        };
        assert!(!background_start("linux", &asked, headless));
    }

    #[test]
    fn headless_only_with_tooling_flags() {
        let plain = run_mode_for(env(None), &args(&["--demo"]), true).unwrap();
        assert!(plain.demo && !plain.headless);
        let snap = run_mode_for(env(None), &args(&["--demo", "--snap", "a.png"]), true).unwrap();
        assert!(snap.headless);
    }
}
