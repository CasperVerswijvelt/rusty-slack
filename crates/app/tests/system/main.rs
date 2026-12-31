//! The app around the window: startup, background, tray, notifications, keys and accessibility.

mod a11y;
mod announced;
mod background;
mod conversation_window;
mod demo_snaps;
mod dialog_names;
mod dialog_returns;
mod list_focus;
mod menu_bar;
mod new_keys;
mod notifications;
mod notify_menus;
mod quit;
mod row_names;
mod settle;
mod shortcut_list;
mod stack;
mod startup;
mod steady;
#[path = "../support/mod.rs"]
mod support;
mod thread_window;
mod toasts;
mod tray;
mod window_a11y;
mod window_closing;
mod window_daily;
mod window_snippets;
mod windows;
