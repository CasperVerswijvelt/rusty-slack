//! Rune UI only: draws `slack-core` view data and sends commands.

pub mod badge;
pub mod lifecycle;
#[cfg(target_os = "linux")]
pub mod linux;
pub mod notify;
pub mod startup;
pub mod tray;
pub mod tray_icon;
pub mod ui;

pub use slack_core::system_tz;

/// The app's identity: bundle id on macOS, AppUserModelID on Windows, tray id and
/// single-instance lock (Linux's window class and desktop entry are `rusty-slack`).
pub const APP_ID: &str = "be.verswijvelt.rusty-slack";
