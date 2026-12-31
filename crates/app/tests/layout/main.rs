//! Fitting the window, and what floats over it: overflow, small windows, zoom, menus, modals and app dialogs.

mod app_controls;
mod app_dialog;
mod app_dialog_controls;
mod app_dialog_motion;
mod first_fit;
mod grow_back;
mod list_over;
mod low_dialogs;
mod low_window;
mod menus;
mod min_window;
mod modal_motion;
mod overflow;
mod overflow_lists;
mod popover_bounds;
mod small_window;
#[path = "../support/mod.rs"]
mod support;
mod title_bar;
mod toast_dialog;
mod wrap_overflow;
mod zoom;
