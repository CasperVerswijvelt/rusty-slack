//! Rune UI only: draws `slack-core` view data and sends commands.

pub mod badge;
pub mod lifecycle;
pub mod notify;
pub mod startup;
pub mod tray;
pub mod tray_icon;
pub mod ui;

pub use slack_core::system_tz;
