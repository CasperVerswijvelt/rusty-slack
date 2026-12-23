//! "Settings…" in the macOS app menu.

use super::State;
use rune::{MenuItem, Tx};

fn open_settings(s: &mut State, tx: &mut Tx) {
    // The app keeps running with its window closed.
    s.window_reopened();
    if let Some(app) = &s.app {
        app.open();
    }
    s.open_prefs_from_menu(tx);
}

/// Disabled when signed out: there is no page to show.
pub fn settings_menu_item(enabled: bool) -> MenuItem<State> {
    MenuItem::new("Settings…", open_settings)
        .key_equivalent("cmd+,".parse().expect("a valid shortcut"))
        // The window handles Cmd+, itself: the item runs only when it does not.
        .keys_first()
        .enabled(enabled)
}

impl State {
    /// Enables or disables the item when signing in or out changed it.
    pub(super) fn update_app_menu(&mut self) {
        let wanted = self.has_workspace() && !self.shows_signin();
        // Before the shell is up there is no menu bar to replace.
        if !self.tray_ready || wanted == self.app_menu_enabled {
            return;
        }
        if let Some(app) = &self.app
            && app.set_menu([settings_menu_item(wanted)]).is_ok()
        {
            self.app_menu_enabled = wanted;
        }
    }
}
