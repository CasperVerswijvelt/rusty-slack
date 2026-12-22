//! Rune UI only: draws `slack-core` view data and sends commands.

#[cfg(target_os = "linux")]
pub mod linux;
pub mod notify;
pub mod startup;
pub mod ui;

pub use slack_core::system_tz;

/// The app's identity: bundle id on macOS, AppUserModelID on Windows, single instance name on
/// Linux (its desktop entry is `rusty-slack`).
pub const APP_ID: &str = "be.verswijvelt.rusty-slack";
