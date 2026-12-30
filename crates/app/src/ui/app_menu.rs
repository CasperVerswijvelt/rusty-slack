//! The macOS menu bar (`slack_core::menu_bar`). A command acts on the window in front, as its
//! shortcut does. The window sees each shortcut first (`keys_first`), so the key and the menu
//! never both run, and a text field keeps its own keys.

use super::{State, WinId, background, keys};
use rune::{CloseResponse, MenuItem, Tx};
use slack_core::shortcuts::WindowAction;
use slack_core::{MenuBarCommand, MenuBarState};

/// The items of the menu bar for `state`, to add to the app's.
pub fn menu_bar_items(state: &MenuBarState) -> Vec<MenuItem<State>> {
    let items = slack_core::menu_bar(state).into_iter().enumerate();
    items
        .map(|(n, item)| {
            let key = item.accelerator();
            let mut made = match item.command {
                Some(command) => {
                    let run = move |s: &mut State, tx: &mut Tx| s.menu_command(command, tx);
                    let made = MenuItem::with_action(item.title, run)
                        .keys_first()
                        .enabled(item.enabled);
                    match key {
                        Some(key) => {
                            made.key_equivalent(key.parse().expect("a shortcut of the table"))
                        }
                        None => made,
                    }
                }
                None => MenuItem::separator(),
            }
            .id(format!("menu-bar-{n}"));
            if let Some(menu) = item.menu {
                made = made.menu(menu);
            }
            made
        })
        .collect()
}

impl State {
    /// What the menu bar shows now. Ask in the main window's turn.
    pub fn menu_bar_state(&mut self) -> MenuBarState {
        let beside = self.front_beside();
        let dialogs = |s: &mut State| (s.modal_open(), s.shortcut_list.is_some());
        let (modal, shortcut_list) = match beside {
            Some(id) => self.in_turn_of(id, dialogs),
            // A dialog of a closed window does not count.
            None if self.closed => (false, false),
            None => dialogs(self),
        };
        let unread =
            (self.view.sections.iter().flat_map(|s| &s.rows)).any(|r| r.unread || r.mentions > 0);
        MenuBarState {
            signed_in: self.signed_in(),
            window_open: beside.is_some() || !self.closed,
            beside: beside.is_some(),
            modal,
            shortcut_list,
            conversation: self.view.selected.is_some() && self.conversation_drawn(),
            can_back: self.view.can_back,
            can_forward: self.view.can_forward,
            can_reopen: self.can_reopen_window(),
            unread,
            sidebar_shown: self.sidebar_shown(),
        }
    }

    /// The conversation window in front.
    fn front_beside(&self) -> Option<WinId> {
        self.front
            .filter(|w| *w != WinId::MAIN && self.has_window(*w))
    }

    /// Replaces the menu bar when what it depends on changed.
    pub(super) fn update_app_menu(&mut self) {
        // Before the shell is up there is no menu bar to replace.
        if !cfg!(target_os = "macos") || !self.tray_ready {
            return;
        }
        let wanted = self.menu_bar_state();
        if wanted == self.app_menu {
            return;
        }
        if let Some(app) = &self.app {
            // It fails only where there is no menu bar (a headless run): asking again is no use.
            let _ = app.set_menu(menu_bar_items(&wanted));
            self.app_menu = wanted;
        }
    }

    /// A pick of the menu bar, in the main window's turn: it acts on the window in front.
    fn menu_command(&mut self, command: MenuBarCommand, tx: &mut Tx) {
        use WindowAction as W;
        // It picks its window itself, and opens none that is closed.
        if command == MenuBarCommand::Window(W::ReopenWindow) {
            return self.reopen_from_menu(tx);
        }
        // Preferences are the main window's, wherever they are asked from.
        let preferences = command == MenuBarCommand::Window(W::Preferences);
        if let Some(id) = self.front_beside().filter(|_| !preferences) {
            match command {
                // Its own `Tx` zooms and closes it: at its next poll.
                MenuBarCommand::Window(a) if a.in_conversation_window() => {
                    self.win_ui_mut(id).asked.push(a);
                }
                MenuBarCommand::Window(W::ToggleSidebar) | MenuBarCommand::OpenInWindow => {}
                MenuBarCommand::Window(_) => {
                    self.open_main();
                    self.in_turn_of(id, |s| {
                        s.hand_to_main(move |s, tx| s.menu_here(command, tx));
                    });
                }
            }
            return;
        }
        if self.closed {
            if command == MenuBarCommand::Window(W::CloseWindow) {
                return;
            }
            // Left open, they would take the command. Preferences stay where they were.
            if !preferences && self.prefs.is_some() {
                self.close_prefs();
            }
        }
        // The app keeps running with its window closed, and a minimized one shows nothing.
        if self.closed || shows_something(command) {
            self.open_main();
        }
        self.menu_here(command, tx);
    }

    /// Does `command` in the window in turn.
    pub(super) fn menu_here(&mut self, command: MenuBarCommand, tx: &mut Tx) {
        use WindowAction as W;
        match command {
            // As the standard Close item, whose key this one takes: under a dialog too.
            MenuBarCommand::Window(W::CloseWindow) => {
                if background::on_close_request(self, tx) == CloseResponse::Close {
                    tx.close_window();
                }
            }
            _ if !self.signed_in() => {}
            MenuBarCommand::Window(W::Preferences) => self.open_prefs_from_menu(tx),
            MenuBarCommand::Window(W::ToggleSidebar) => {
                if !self.modal_open() {
                    self.toggle_list();
                }
            }
            MenuBarCommand::Window(a) => {
                keys::run(self, a, None, tx);
                self.blur_if_search_closed(tx);
            }
            MenuBarCommand::OpenInWindow => {
                if let Some(channel) = self.view.selected.clone()
                    && self.conversation_drawn()
                    && !self.modal_open()
                {
                    self.open_in_window(&channel, tx);
                }
            }
        }
    }
}

/// Whether `command` puts something new in the main window.
fn shows_something(command: MenuBarCommand) -> bool {
    use WindowAction as W;
    !matches!(
        command,
        MenuBarCommand::OpenInWindow
            | MenuBarCommand::Window(W::CloseWindow | W::ZoomIn | W::ZoomOut | W::ZoomReset)
    )
}
