//! The tray icon's side of the state: what it should show now, applied only when that changed, and
//! what its menu picks do.

use super::*;
use crate::tray::TraySink;
use slack_core::{
    Status, TrayCommand, TrayInput, TrayView, must_reopen, start_needs_window, tray_view,
};

/// A start in the background (`--background`), while it lasts.
#[derive(Default)]
pub(super) struct Background {
    /// The window has not been asked for yet.
    hidden: bool,
    /// The tray still has its time to appear: its absence opens nothing.
    awaits_tray: bool,
}

impl State {
    /// What the tray shows now; `None` before the shell is up (`tray_ready`) or when the person
    /// turned it off.
    fn tray_wanted(&self) -> Option<TrayView> {
        if !self.tray_ready || !self.settings.tray_icon {
            return None;
        }
        let v = self.view_state();
        Some(tray_view(&TrayInput {
            signed_in: self.signed_in(),
            connected: v.status == Status::Ready,
            badge: self.dock_badge(),
            held: v.dnd_badge,
            snoozed: v.dnd_menu.paused_until_label.is_some(),
            pause_options: &v.dnd_menu.options,
        }))
    }

    /// Whether the tray's going leaves a closed window nothing can bring back.
    pub fn tray_lost_window(&self, macos: bool, tray_live: bool) -> bool {
        !self.background.awaits_tray && must_reopen(macos, tray_live, self.closed)
    }

    /// Starts with the window closed: call it once the tray sink is set.
    pub fn start_in_background(&mut self) {
        self.background = Background {
            hidden: true,
            awaits_tray: true,
        };
        self.window_closed();
        self.tray_ready();
        if let Some(app) = self.app.clone().filter(|_| self.closed) {
            crate::tray::await_tray(app);
        }
    }

    /// The tray had its time.
    pub(crate) fn tray_wait_over(&mut self) {
        self.background.awaits_tray = false;
    }

    /// The window is on its way, however it was asked for.
    pub(super) fn end_background_start(&mut self) {
        if self.background.hidden {
            for i in 0..self.workspaces.len() {
                let opened = Command::Files(slack_core::FilesCommand::WindowOpened);
                self.at(i, |s| s.command(opened));
            }
        }
        self.background = Background::default();
    }

    fn start_wants_window(&self) -> bool {
        let unreadable = self
            .workspaces
            .iter()
            .any(|w| w.view.status.session_unreadable());
        start_needs_window(self.settings.tray_icon, self.signed_in(), unreadable)
    }

    /// Puts the tray on screen, updates it or takes it away, when what it shows changed.
    pub fn update_tray(&mut self) {
        // The app menu follows the same sign-in changes.
        #[cfg(target_os = "macos")]
        self.update_app_menu();
        if self.background.hidden && self.start_wants_window() {
            self.window_reopened();
            if let Some(app) = &self.app {
                app.open();
            }
        }
        let wanted = self.tray_wanted();
        if wanted != self.tray_shown {
            self.tray_sink.apply(wanted.as_ref());
            self.tray_shown = wanted;
        }
    }

    /// The system's shell is up (`App::on_ready`; on macOS a status item needs the main thread
    /// after AppKit started): the tray may appear.
    pub fn tray_ready(&mut self) {
        self.tray_ready = true;
        self.update_tray();
    }

    /// Where the tray goes from now on: a no-op until the app installs the real one.
    pub fn set_tray_sink(&mut self, sink: Arc<dyn TraySink>) {
        self.tray_sink = sink;
    }

    /// Preferences > General: shows or hides the tray icon at once.
    pub(super) fn set_tray_icon(&mut self, on: bool) {
        self.change_settings(|s: &mut Settings| s.tray_icon = on);
        self.update_tray();
    }

    /// The Preferences toggle, for tests.
    #[cfg(feature = "test-support")]
    pub fn set_tray_icon_for_test(&mut self, on: bool) {
        self.set_tray_icon(on);
    }

    /// A pick in the tray menu (the window is already on its way back for those that need it).
    /// Quit is the sink's.
    pub fn tray_command(&mut self, cmd: TrayCommand, tx: &mut Tx) {
        match cmd {
            TrayCommand::Open => self.window_reopened(),
            TrayCommand::Pause(pause) => self.command(Command::Snooze { pause }),
            TrayCommand::PauseCustom => {
                self.window_reopened();
                self.open_pause_modal();
            }
            TrayCommand::Resume => self.command(Command::EndSnooze),
            TrayCommand::SetStatus => {
                self.window_reopened();
                self.open_status_modal(tx);
            }
            TrayCommand::Preferences => {
                self.window_reopened();
                self.open_prefs_from_menu(tx);
            }
            TrayCommand::Quit => tx.quit(),
        }
    }
}
