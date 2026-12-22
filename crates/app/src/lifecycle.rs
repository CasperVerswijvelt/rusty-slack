//! Whether closing the window leaves the app running, and the app's identity.

use crate::notify::real_allowed;
use crate::startup::RunMode;
use std::ffi::OsString;
use std::sync::atomic::{AtomicBool, Ordering};

/// The app id every platform uses: the macOS bundle id, the Windows AppUserModelID, the tray id
/// and the single-instance lock (and, on Linux, the id for the window class and desktop file).
pub const APP_ID: &str = "be.verswijvelt.rusty-slack";

/// The tray icon is on screen right now (the tray sink keeps it true). Windows and Linux have no
/// Dock: without a tray there is no way back to a closed window, so closing quits there.
static TRAY: AtomicBool = AtomicBool::new(false);

pub fn set_tray(live: bool) {
    TRAY.store(live, Ordering::Relaxed);
}

/// A closed window can be brought back: the Dock icon on macOS, a live tray icon elsewhere.
pub fn can_reopen() -> bool {
    slack_core::can_reopen(cfg!(target_os = "macos"), TRAY.load(Ordering::Relaxed))
}

/// Whether this run may touch the real system shell (badge, tray, instance lock): [`real_allowed`],
/// and never the demo.
pub fn real_shell_allowed(env: impl Fn(&str) -> Option<OsString>, mode: RunMode) -> bool {
    !mode.demo && real_allowed(env, mode)
}
