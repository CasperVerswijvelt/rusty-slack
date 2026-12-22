//! Whether closing the window leaves the app running.

/// The tray icon exists (the tray task turns this on). Windows and Linux have no Dock: without a
/// tray there is no way back to a closed window, so closing quits there.
pub const TRAY: bool = false;

/// A closed window can be brought back: the Dock icon on macOS, the tray icon elsewhere.
pub const fn can_reopen() -> bool {
    cfg!(target_os = "macos") || TRAY
}
