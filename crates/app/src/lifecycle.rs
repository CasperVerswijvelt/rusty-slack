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

/// Whether this run may touch the real system shell (badge, instance lock): [`real_allowed`],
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

/// What a quit signal (Linux) does.
#[derive(Debug, PartialEq, Eq)]
pub enum QuitStep {
    /// Quit as Quit does, without its question.
    Quit,
    /// End now, cleanup or not: asked twice.
    End,
    /// Nothing: the quit under way goes on.
    Wait,
}

/// The quit signals so far.
#[derive(Default)]
pub struct Quits {
    asked: bool,
    /// Only hangups so far: the next other signal is the system's own, not a second ask.
    only_hangup: bool,
}

impl Quits {
    /// `hangup` is SIGHUP. It never ends a quit under way, and one that started the quit leaves
    /// it running through the next other signal too: a logout sends both, in either order.
    pub fn signal(&mut self, hangup: bool) -> QuitStep {
        if !std::mem::replace(&mut self.asked, true) {
            self.only_hangup = hangup;
            return QuitStep::Quit;
        }
        if hangup || std::mem::take(&mut self.only_hangup) {
            return QuitStep::Wait;
        }
        QuitStep::End
    }
}

/// Whether the process started with signal `number` ignored (`nohup`, a script's `&`), from
/// `/proc/self/status`: bit `number - 1` of its `SigIgn` mask.
pub fn signal_ignored(status: &str, number: i32) -> bool {
    let mask = status.lines().find_map(|l| l.strip_prefix("SigIgn:"));
    mask.and_then(|m| u64::from_str_radix(m.trim(), 16).ok())
        .is_some_and(|m| m & (1 << (number - 1)) != 0)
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
    fn a_first_signal_quits_and_a_second_ends_at_once() {
        let mut quits = Quits::default();
        assert_eq!(quits.signal(false), QuitStep::Quit);
        assert_eq!(quits.signal(false), QuitStep::End);
    }

    /// A logout sends a hangup right after the termination: that must not cut the cleanup short.
    #[test]
    fn a_hangup_after_a_signal_leaves_the_quit_running() {
        let mut quits = Quits::default();
        assert_eq!(quits.signal(false), QuitStep::Quit);
        assert_eq!(quits.signal(true), QuitStep::Wait);
        assert_eq!(quits.signal(false), QuitStep::End);
    }

    /// Or the hangup comes first, as the terminal dies: the termination after it waits too.
    #[test]
    fn the_first_other_signal_after_a_hangup_waits() {
        let mut quits = Quits::default();
        assert_eq!(quits.signal(true), QuitStep::Quit);
        assert_eq!(quits.signal(true), QuitStep::Wait);
        assert_eq!(quits.signal(false), QuitStep::Wait);
        assert_eq!(quits.signal(true), QuitStep::Wait);
        assert_eq!(quits.signal(false), QuitStep::End);
    }

    #[test]
    fn ignored_signals_are_read_from_the_process_status() {
        const HUP: i32 = 1;
        const INT: i32 = 2;
        let status = |mask: &str| format!("Name:\trusty-slack\nSigIgn:\t{mask}\nSigCgt:\t0\n");
        assert!(signal_ignored(&status("0000000000000001"), HUP));
        assert!(!signal_ignored(&status("0000000000000001"), INT));
        assert!(signal_ignored(&status("0000000000001003"), HUP));
        assert!(signal_ignored(&status("0000000000001002"), INT));
        assert!(!signal_ignored(&status("0000000000001000"), HUP));
        assert!(!signal_ignored("", HUP));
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
