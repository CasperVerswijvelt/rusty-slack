//! The app outliving its window: the close and quit hooks, the app icon badge, and what a closed
//! window means for focus (so a closed window notifies and reads nothing).

use super::*;
use crate::badge::BadgeSink;
use rune::{CloseResponse, PowerEvent};
use slack_core::record::ScreenFlags;
use slack_core::{CloseAction, DockBadge, close_action, dock_badge};

/// The close button of any window (Cmd+W, the native close): the app keeps running while another
/// window is open, or when it can be brought back and there is an account; otherwise it quits.
/// Only a held quit keeps the window.
pub fn on_close_request(s: &mut State, tx: &mut Tx) -> CloseResponse {
    if s.close_requested(s.can_reopen()) == CloseAction::Quit {
        // The window stays for the question.
        if s.hold_quit(tx) {
            return CloseResponse::Defer;
        }
        tx.quit();
    }
    CloseResponse::Close
}

/// The window closed (also on the way to a quit): drafts are written, and the core hears nobody
/// looks any more.
pub fn on_close(s: &mut State, tx: &mut Tx) {
    s.flush_drafts();
    s.window_closed();
    s.save_window();
    s.record_away(ScreenFlags::default(), tx);
    tx.set_animated_images_paused(true);
}

/// The app quits (Cmd+Q, the app or Dock menu, logout, shutdown): drafts are written, the read
/// marks due are sent, a recording is finished, and the badge and the demo's clips go. Never
/// blocks the quit for long: a microphone or camera that hangs is given up after 5 s.
pub fn on_quit(s: &mut State, tx: &mut Tx) {
    s.flush(true);
    // What core knows of its sends by now: a recording that was sent must not come back.
    s.refresh();
    if s.take_recording_outcomes(tx) {
        // The text of a send that failed is a draft again.
        s.flush_drafts();
    }
    // Before the demo's clips and recordings are deleted.
    s.stop_clip();
    let quitting = ScreenFlags {
        window_closed: true,
        ..ScreenFlags::default()
    };
    s.record_away_all(quitting, tx);
    s.finish_capture(slack_camera::FINISH_DEADLINE, tx);
    s.clear_badge();
    s.save_window();
    s.remove_demo_media();
    // What `scripts/desktop-check` looks for: a demo saves nothing a script could read.
    #[cfg(debug_assertions)]
    if s.demo {
        eprintln!("rusty-slack: quit cleanup done");
    }
}

/// The computer sleeps, its screen locks or another user takes over: a recording stops. Coming
/// back needs nothing, since nothing starts meanwhile.
pub fn on_power(s: &mut State, event: PowerEvent, tx: &mut Tx) {
    use PowerEvent::{ScreenLocked, SessionInactive, WillSleep};
    if matches!(event, WillSleep | ScreenLocked | SessionInactive) {
        let away = ScreenFlags {
            away: true,
            ..ScreenFlags::default()
        };
        s.record_away_all(away, tx);
    }
}

/// The Dock icon was clicked (or the app launched again) while it runs: a closed main window comes
/// back. Rune's default opens it only when there is no other window, and a conversation may have
/// one, minimized or not.
pub fn on_reopen(s: &mut State, _has_visible_window: bool, _: &mut Tx) -> bool {
    let closed = s.closed;
    if closed {
        s.open_main();
    }
    closed
}

impl State {
    /// What closing the window in turn does now. The sign-in screen has nothing to keep running.
    pub fn close_requested(&self, can_reopen: bool) -> CloseAction {
        close_action(self.another_open(), self.signed_in(), can_reopen)
    }

    /// A window beside the one in turn is open.
    pub(super) fn another_open(&self) -> bool {
        let here = self.win_id();
        let open = |(_, w): (usize, &WinUi)| w.id != here && w.native.is_open();
        !self.in_main() && !self.closed || self.extras().any(open)
    }

    /// Deletes the temporary folder the demo plays clips from.
    pub fn remove_demo_media(&self) {
        #[cfg(feature = "test-support")]
        if let Some(dir) = &self.demo_media {
            let _ = std::fs::remove_dir_all(dir);
            return;
        }
        if self.demo {
            slack_core::remove_demo_media();
        }
    }

    /// The window closed: it shows nothing, so no message is viewed and the open conversation
    /// notifies like any other.
    pub fn window_closed(&mut self) {
        self.closed = true;
        self.stop_own_clip();
        // A new window gets the zoomed minimum size again (`on_placement`).
        self.frame.min_screen = None;
        self.frame.undersized = Default::default();
        self.window_focus(false);
        for w in &self.workspaces {
            w.media.window_gone(WinId::MAIN);
        }
    }

    /// The window is back (Dock icon, notification, tray). It counts as unfocused until Rune
    /// reports focus (`window_focus`): a new window may open behind others, and nothing in it is
    /// read unseen.
    pub fn window_reopened(&mut self) {
        self.closed = false;
        self.end_background_start();
    }

    /// Opens the main window, or brings it forward.
    pub(super) fn open_main(&mut self) {
        #[cfg(feature = "test-support")]
        {
            self.raised += 1;
        }
        self.window_reopened();
        if let Some(app) = &self.app {
            app.open();
        }
    }

    /// Something outside the app can bring its closed window back.
    fn can_reopen(&self) -> bool {
        #[cfg(feature = "test-support")]
        if self.no_way_back {
            return false;
        }
        crate::lifecycle::can_reopen()
    }

    /// An extra window went by itself. When it was the last and nothing can bring the closed main
    /// one back, that one opens.
    pub(super) fn keep_a_window(&mut self) {
        if self.tray_lost_window(false, self.can_reopen()) {
            self.open_main();
        }
    }

    /// Whether the window is closed with the app still running.
    pub fn is_window_closed(&self) -> bool {
        self.closed
    }

    /// The app icon badge now: mentions, unread direct messages and due reminders over every
    /// signed-in workspace, the open one included.
    pub fn dock_badge(&self) -> DockBadge {
        dock_badge(
            self.workspaces
                .iter()
                .map(|w| (w.view.rail_badge(), &w.view.status)),
        )
    }

    /// Sets the badge when it changed.
    pub fn update_badge(&mut self) {
        let badge = self.dock_badge();
        if self.badge_shown != Some(badge) {
            self.badge_shown = Some(badge);
            self.badge_sink.set(badge);
        }
        // The tray shows the same numbers, and moves with the same view changes.
        self.update_tray();
    }

    /// Takes the badge off (quit).
    pub fn clear_badge(&mut self) {
        self.badge_shown = Some(DockBadge::None);
        self.badge_sink.set(DockBadge::None);
    }

    /// Where the badge goes from now on: a no-op until the app installs the real one.
    pub fn set_badge_sink(&mut self, sink: Arc<dyn BadgeSink>) {
        self.badge_sink = sink;
        self.badge_shown = None;
        self.update_badge();
    }

    /// How often the main window was opened or brought forward. For tests.
    #[cfg(feature = "test-support")]
    pub fn raise_count(&self) -> u32 {
        self.raised
    }

    /// How many times the drafts were flushed. For tests.
    #[cfg(feature = "test-support")]
    pub fn flush_count(&self) -> u32 {
        self.flushes.get()
    }
}
