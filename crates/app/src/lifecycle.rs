//! Whether closing the window leaves the app running.

use crate::notify::real_allowed;
use crate::startup::RunMode;
use std::ffi::OsString;
use std::sync::{Mutex, PoisonError};

/// The tray icon is on screen right now (the tray sink keeps it true). Windows and Linux have no
/// Dock: without a tray there is no way back to a closed window, so closing quits there.
static TRAY: Mutex<bool> = Mutex::new(false);

/// Records what `read` answers, and returns it. Reading and writing are one step: a report from
/// the tray's thread cannot be overwritten by an answer read before it.
pub fn set_tray(read: impl FnOnce() -> bool) -> bool {
    store(&TRAY, read)
}

/// The tray icon is on screen, as last reported.
pub fn tray_is_live() -> bool {
    *TRAY.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A closed window can be brought back: the Dock icon on macOS, a live tray icon elsewhere.
pub fn can_reopen() -> bool {
    slack_core::can_reopen(cfg!(target_os = "macos"), tray_is_live())
}

/// Whether this run may touch the real system shell (badge, tray, instance lock): [`real_allowed`],
/// and never the demo.
pub fn real_shell_allowed(env: impl Fn(&str) -> Option<OsString>, mode: RunMode) -> bool {
    !mode.demo && real_allowed(env, mode)
}

/// Whether this run may put the tray icon on screen: [`real_allowed`], and in a demo only with
/// `RUSTY_SLACK_DEMO_TRAY=1` (`scripts/desktop-check`). The icon alone: it reads nothing.
pub fn tray_allowed(env: impl Fn(&str) -> Option<OsString>, mode: RunMode) -> bool {
    (!mode.demo || env("RUSTY_SLACK_DEMO_TRAY").is_some_and(|v| v == "1"))
        && real_allowed(env, mode)
}

fn store(flag: &Mutex<bool>, read: impl FnOnce() -> bool) -> bool {
    let mut flag = flag.lock().unwrap_or_else(PoisonError::into_inner);
    *flag = read();
    *flag
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A report from the tray's thread cannot land between `create`'s read and its write.
    #[test]
    fn the_tray_flag_is_held_while_the_answer_is_read() {
        let flag = Mutex::new(false);
        assert!(store(&flag, || {
            assert!(flag.try_lock().is_err());
            true
        }));
        assert!(*flag.lock().unwrap());
    }

    #[test]
    fn the_real_shell_is_never_touched_in_demo_snap_or_claude_code() {
        let env = |set: &'static [&'static str]| {
            move |k: &str| set.contains(&k).then(|| OsString::from("1"))
        };
        let run = RunMode {
            demo: false,
            headless: false,
        };
        assert!(real_shell_allowed(env(&[]), run));
        assert!(!real_shell_allowed(env(&["CLAUDECODE"]), run));
        assert!(!real_shell_allowed(env(&[]), RunMode { demo: true, ..run }));
        assert!(!real_shell_allowed(
            env(&[]),
            RunMode {
                headless: true,
                ..run
            }
        ));
    }

    #[test]
    fn a_demo_gets_a_tray_only_when_asked() {
        let env = |set: &'static [(&str, &str)]| {
            move |k: &str| {
                set.iter()
                    .find(|(n, _)| *n == k)
                    .map(|(_, v)| OsString::from(v))
            }
        };
        let demo = RunMode {
            demo: true,
            headless: false,
        };
        const ASK: (&str, &str) = ("RUSTY_SLACK_DEMO_TRAY", "1");
        assert!(tray_allowed(env(&[ASK]), demo));
        assert!(!tray_allowed(env(&[]), demo));
        assert!(!tray_allowed(env(&[("RUSTY_SLACK_DEMO_TRAY", "0")]), demo));
        assert!(!tray_allowed(env(&[ASK, ("CLAUDECODE", "1")]), demo));
        let snap = RunMode {
            headless: true,
            ..demo
        };
        assert!(!tray_allowed(env(&[ASK]), snap));
        // It asks for the icon alone, never for the instance lock, the badge or notices.
        assert!(!real_shell_allowed(env(&[ASK]), demo));
        assert!(tray_allowed(
            env(&[]),
            RunMode {
                demo: false,
                ..demo
            }
        ));
    }
}
