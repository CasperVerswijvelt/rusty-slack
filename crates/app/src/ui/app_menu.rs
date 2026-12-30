//! The app's own items in the macOS menus: "Settings…" and "Reopen Last Closed Window". Off
//! macOS the window has no menu bar.

use super::State;
use rune::{MenuItem, Tx};

fn open_settings(s: &mut State, tx: &mut Tx) {
    // The app keeps running with its window closed.
    s.open_main();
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

/// In the Window menu, by "Close". Disabled with no closed window to reopen.
pub fn reopen_menu_item(enabled: bool) -> MenuItem<State> {
    MenuItem::new("Reopen Last Closed Window", State::reopen_from_menu)
        .menu("Window")
        .key_equivalent("cmd+shift+w".parse().expect("a valid shortcut"))
        // As Settings: the window handles the key itself.
        .keys_first()
        .enabled(enabled)
}

impl State {
    /// Enables or disables the items when what they need changed.
    pub(super) fn update_app_menu(&mut self) {
        let wanted = (self.signed_in(), self.can_reopen_window());
        // Before the shell is up there is no menu bar to replace.
        if !self.tray_ready || wanted == self.app_menu_enabled {
            return;
        }
        let items = [settings_menu_item(wanted.0), reopen_menu_item(wanted.1)];
        if let Some(app) = &self.app {
            // It fails only where there is no menu bar (a headless run): asking again is no use.
            let _ = app.set_menu(items);
            self.app_menu_enabled = wanted;
        }
    }
}
