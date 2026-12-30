//! The macOS menu bar as data: what is in it and what can run now. Its shortcuts are those of
//! the shortcut table.

use crate::RailTab;
use crate::shortcuts::{Action, BINDINGS, Chord, Held, Key, Platform, ToolkitAction, WindowAction};

/// What an item does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuBarCommand {
    /// The action of a shortcut.
    Window(WindowAction),
    /// The conversation shown, in a window of its own.
    OpenInWindow,
}

/// What the menu bar depends on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MenuBarState {
    pub signed_in: bool,
    /// A window is in front, or the main one is open.
    pub window_open: bool,
    /// A conversation window is in front: it has no sidebar and is its own window already.
    pub beside: bool,
    /// A dialog is open in the window in front.
    pub modal: bool,
    /// That dialog is the shortcut list.
    pub shortcut_list: bool,
    /// The main window shows a conversation.
    pub conversation: bool,
    pub can_back: bool,
    pub can_forward: bool,
    /// There is a closed conversation window to reopen.
    pub can_reopen: bool,
    pub unread: bool,
    pub sidebar_shown: bool,
}

impl MenuBarState {
    /// Before the first window reports: what a signed-in launch has.
    pub const START: MenuBarState = MenuBarState {
        signed_in: true,
        window_open: true,
        beside: false,
        modal: false,
        shortcut_list: false,
        conversation: true,
        can_back: false,
        can_forward: false,
        can_reopen: false,
        unread: true,
        sidebar_shown: true,
    };

    fn can(&self, command: MenuBarCommand) -> bool {
        use WindowAction as W;
        // It has the standard Close item's key: always there while there is a window.
        if command == MenuBarCommand::Window(W::CloseWindow) {
            return self.window_open;
        }
        if !self.signed_in {
            return false;
        }
        match command {
            MenuBarCommand::Window(W::ZoomIn | W::ZoomOut | W::ZoomReset) => self.window_open,
            // Under a dialog it only closes its own list.
            MenuBarCommand::Window(W::Shortcuts) => !self.modal || self.shortcut_list,
            _ if self.modal => false,
            MenuBarCommand::OpenInWindow => !self.beside && self.conversation,
            MenuBarCommand::Window(W::ToggleSidebar) => !self.beside,
            MenuBarCommand::Window(W::Back) => self.can_back,
            MenuBarCommand::Window(W::Forward) => self.can_forward,
            MenuBarCommand::Window(W::ReopenWindow) => self.can_reopen,
            MenuBarCommand::Window(W::PreviousUnread | W::NextUnread) => self.unread,
            MenuBarCommand::Window(_) => true,
        }
    }
}

/// One line of the menu bar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MenuBarItem {
    /// The top menu's name; None is the app menu.
    pub menu: Option<&'static str>,
    pub title: &'static str,
    /// None for a separator.
    pub command: Option<MenuBarCommand>,
    pub enabled: bool,
}

impl MenuBarItem {
    /// The table's macOS chord as a menu key equivalent ("cmd+shift+a").
    pub fn accelerator(&self) -> Option<String> {
        let MenuBarCommand::Window(action) = self.command? else {
            return None;
        };
        menu_chord(action).map(accelerator)
    }
}

/// The chord the table shows first for `action` on macOS.
fn menu_chord(action: WindowAction) -> Option<Chord> {
    // Cmd+W is the system's there, listed as the toolkit's.
    let toolkit = (action == WindowAction::CloseWindow)
        .then_some(Action::Toolkit(ToolkitAction::CloseWindow));
    BINDINGS
        .iter()
        .filter(|b| b.action == Action::Window(action) || Some(b.action) == toolkit)
        .find_map(|b| b.chords(Platform::Mac).first().copied())
}

fn accelerator(c: Chord) -> String {
    let held = |h: Held| h == Held::Yes;
    let mut out = String::new();
    for (down, name) in [
        (held(c.ctrl), "ctrl+"),
        (held(c.alt), "alt+"),
        (held(c.shift), "shift+"),
        (held(c.primary), "cmd+"),
    ] {
        if down {
            out.push_str(name);
        }
    }
    match c.key {
        Key::Char(c) => out.push(c),
        Key::Up => out.push_str("up"),
        Key::Down => out.push_str("down"),
        Key::Left => out.push_str("left"),
        Key::Right => out.push_str("right"),
        Key::PageUp => out.push_str("pageup"),
        Key::PageDown => out.push_str("pagedown"),
        // No menu item has another key.
        _ => {}
    }
    out
}

/// A menu (none for the app's own) and its entries, `None` a separator.
type Menu = (
    Option<&'static str>,
    Vec<Option<(&'static str, MenuBarCommand)>>,
);

/// The menu bar's items for `state`, in order. The system adds About, Edit and Window.
pub fn menu_bar(state: &MenuBarState) -> Vec<MenuBarItem> {
    use MenuBarCommand::{OpenInWindow, Window};
    use WindowAction as W;
    let sidebar = if state.sidebar_shown {
        "Hide sidebar"
    } else {
        "Show sidebar"
    };
    let sep = None;
    let menus: [Menu; 6] = [
        (None, vec![Some(("Settings…", Window(W::Preferences)))]),
        (
            Some("File"),
            vec![
                Some(("New message", Window(W::NewMessage))),
                Some(("Open in new window", OpenInWindow)),
                sep,
                Some(("Close window", Window(W::CloseWindow))),
            ],
        ),
        (
            Some("View"),
            vec![
                Some(("Actual size", Window(W::ZoomReset))),
                Some(("Zoom in", Window(W::ZoomIn))),
                Some(("Zoom out", Window(W::ZoomOut))),
                sep,
                Some((sidebar, Window(W::ToggleSidebar))),
                Some(("Search", Window(W::Search))),
            ],
        ),
        (
            Some("Go"),
            vec![
                Some(("Back", Window(W::Back))),
                Some(("Forward", Window(W::Forward))),
                sep,
                Some(("Jump to conversation", Window(W::SearchMenu))),
                Some(("Unread messages", Window(W::Unreads))),
                Some(("Threads", Window(W::Threads))),
                sep,
                Some(("Home", Window(W::Home))),
                Some(("Direct messages", Window(W::Dms))),
                Some(("Activity", Window(W::Activity))),
                Some(("Later", Window(W::Tab(RailTab::Later)))),
                Some(("Files", Window(W::Tab(RailTab::Files)))),
                sep,
                Some(("Previous unread", Window(W::PreviousUnread))),
                Some(("Next unread", Window(W::NextUnread))),
            ],
        ),
        (
            Some("Window"),
            vec![Some(("Reopen last closed window", Window(W::ReopenWindow)))],
        ),
        (
            Some("Help"),
            vec![Some(("Keyboard shortcuts", Window(W::Shortcuts)))],
        ),
    ];
    menus
        .into_iter()
        .flat_map(|(menu, items)| {
            items.into_iter().map(move |item| MenuBarItem {
                menu,
                title: item.map_or("", |i| i.0),
                command: item.map(|i| i.1),
                enabled: item.is_some_and(|i| state.can(i.1)),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn enabled(state: MenuBarState) -> Vec<&'static str> {
        let items = menu_bar(&state).into_iter();
        items.filter(|i| i.enabled).map(|i| i.title).collect()
    }

    #[test]
    fn every_item_shows_the_tables_chord() {
        let all = menu_bar(&MenuBarState::START);
        let keys: Vec<(&str, Option<String>)> = (all.iter())
            .filter(|i| i.command.is_some())
            .map(|i| (i.title, i.accelerator()))
            .collect();
        for (title, key) in &keys {
            assert_eq!(key.is_none(), *title == "Open in new window", "{title}");
        }
        let of = |t| keys.iter().find(|k| k.0 == t).and_then(|k| k.1.as_deref());
        assert_eq!(of("Close window"), Some("cmd+w"));
        assert_eq!(of("Unread messages"), Some("shift+cmd+a"));
        assert_eq!(of("Next unread"), Some("alt+shift+down"));
        assert_eq!(of("Later"), Some("ctrl+4"));
        assert_eq!(of("Reopen last closed window"), Some("shift+cmd+w"));
        let mut chords: Vec<_> = keys.iter().filter_map(|k| k.1.as_ref()).collect();
        let all = chords.len();
        chords.sort();
        chords.dedup();
        assert_eq!(chords.len(), all, "a chord stands twice");
    }

    #[test]
    fn what_cannot_run_is_disabled() {
        let out = MenuBarState {
            signed_in: false,
            ..MenuBarState::START
        };
        assert_eq!(enabled(out), ["Close window"]);
        let beside = enabled(MenuBarState {
            beside: true,
            ..MenuBarState::START
        });
        assert!(!beside.contains(&"Open in new window") && !beside.contains(&"Hide sidebar"));
        assert!(beside.contains(&"New message") && !beside.contains(&"Back"));
        assert!(!beside.contains(&"Reopen last closed window"));
        let closed = enabled(MenuBarState {
            can_reopen: true,
            ..MenuBarState::START
        });
        assert!(closed.contains(&"Reopen last closed window"));
        let modal = enabled(MenuBarState {
            modal: true,
            ..MenuBarState::START
        });
        let left = ["Close window", "Actual size", "Zoom in", "Zoom out"];
        assert_eq!(modal, left);
        let list = enabled(MenuBarState {
            modal: true,
            shortcut_list: true,
            ..MenuBarState::START
        });
        assert!(list.contains(&"Keyboard shortcuts") && !list.contains(&"New message"));
    }
}
