//! Linux desktop integration: the app id, the window icon and the notifications' identity.

use crate::startup::RunMode;
use slack_core::APP_NAME;

/// The name of `packaging/linux/rusty-slack.desktop`, which compositors look up by this id.
const DESKTOP_ID: &str = "rusty-slack";
const ICON: &[u8] = include_bytes!("../assets/icon-512.png");

/// Before the window opens.
pub fn identify(mode: RunMode) {
    rune::set_app_id(DESKTOP_ID);
    // Shown where no installed desktop entry has the app id.
    if !mode.headless
        && let Err(e) = rune::set_app_icon(ICON)
    {
        eprintln!("rusty-slack: {e}");
    }
}

/// Gives notifications the app's name, and its desktop entry, which the icon comes from.
pub fn name_notifications() {
    let identity = rune_notify::Identity::new(DESKTOP_ID, APP_NAME);
    if let Err(e) = rune_notify::register(&identity) {
        eprintln!("rusty-slack: notifications: {e}");
    }
}
