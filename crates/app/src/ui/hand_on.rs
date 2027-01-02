//! A control that goes, or is disabled, with the keyboard on it hands the focus on
//! (docs/accessibility.md): to what it stood for, else to what [`State::focus_rest`] says.

use super::{Pane, Slot, State, toast};
use rune::{LiveRegion, Tx};
use slack_core::{Status, ViewState, page_said};

impl State {
    /// The message box (New message's field while that shows). Where there is none (a view, the
    /// search results, the "Files and links" tab), the first control of what stands there. A
    /// thread's reply box, the pane's or a card's, is its own.
    pub(super) fn focus_rest(&mut self, pane: Pane, tx: &mut Tx) {
        let channel = pane.is_channel() && self.new_msg.is_none();
        if channel && (self.view_shown() || self.view.search.is_some() || self.files_tab(pane)) {
            tx.focus_next_in("main-slot", tx.focus_visible());
        } else {
            tx.blur();
            self.focus_composer(pane);
        }
    }

    /// What the focused control stood on may have gone since `before`.
    pub(super) fn hand_on(&mut self, before: &ViewState, tx: &mut Tx) {
        self.say_page(before, tx);
        let Some(key) = tx.focused().map(str::to_string) else {
            return;
        };
        let channel = self.pane(Slot::Channel);
        let seq = |v: &ViewState| v.toast.as_ref().map(|t| t.seq);
        if key == toast::UNDO_KEY && seq(before) != seq(&self.view) {
            return self.focus_rest(channel, tx);
        }
        // A header tab hidden from another window while it holds the focus here.
        if before.selected == self.view.selected && self.tab_gone(&key, channel) {
            return self.focus_rest(channel, tx);
        }
        // "Try again" and "Sign in again", gone with their banner.
        if key.starts_with("banner-") && before.status != self.view.status {
            let now = match self.view.status {
                // It stands over every other banner.
                _ if self.signin_failed => Some("banner-signin-retry"),
                Status::Offline => Some("banner-offline-retry"),
                Status::Error(_) => Some("banner-error-retry"),
                Status::SignedOut { by_user: false } => Some("banner-ended-retry"),
                // The update notice stands while nothing else wants the slot.
                _ => (key.starts_with("banner-update-") && !self.view.connecting_banner)
                    .then_some(key.as_str()),
            };
            match now {
                Some(now) if now != key => tx.focus_when_shown(now, tx.focus_visible()),
                Some(_) => {}
                None => self.focus_rest(channel, tx),
            }
        }
    }

    /// A turned page of a PDF is said, and its button that has no page left hands on to the
    /// other.
    fn say_page(&mut self, before: &ViewState, tx: &mut Tx) {
        let (Some(old), Some(new)) = (&before.pdf_view, &self.view.pdf_view) else {
            return;
        };
        if old.file_id != new.file_id || old.label().is_none() || old.label() == new.label() {
            return;
        }
        let Some(label) = new.label() else { return };
        let (previous, next) = (new.has_previous(), new.has_next());
        tx.announce(page_said(&label), LiveRegion::Polite);
        let other = match tx.focused() {
            Some("viewer-page-previous") if !previous => "viewer-page-next",
            Some("viewer-page-next") if !next => "viewer-page-previous",
            _ => return,
        };
        tx.focus(other, tx.focus_visible());
    }
}
