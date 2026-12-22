//! Rune UI only: draws `slack-core` view data and sends commands.

pub mod notify;
pub mod startup;
pub mod ui;

pub use slack_core::system_tz;

/// The app's identity: bundle id on macOS, AppUserModelID on Windows, desktop entry id on Linux.
/// One value for notifications, and later the tray and single instance.
pub const APP_ID: &str = "be.verswijvelt.rusty-slack";
