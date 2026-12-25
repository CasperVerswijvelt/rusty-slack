//! The commands that only open something (`slack_core::SlashOpen`): each does what its button
//! or shortcut does.

use super::{Pane, State, edit_flow::Return, menu::Menu, notify_menu::HEADER_BELL, pane_info};
use rune::Tx;
use rune_kit::Placement;
use slack_core::{
    ActivityFilter, DraftsTab, FEEDBACK_URL, LaterTab, MenuOpen, SlashOpen, SlashOpened, ViewKind,
    ViewState, composer_key,
};

impl State {
    /// A hidden workspace's request is not carried out later, when it shows again.
    pub(super) fn slash_open_hidden(&mut self, view: &ViewState) {
        if let Some(asked) = view.slash_open.as_ref().filter(|_| self.taking_hidden) {
            self.slash_seq = asked.seq;
        }
    }

    /// Carries out the last open command, once. True when there was a new one.
    pub(super) fn poll_slash_open(&mut self, tx: &mut Tx) -> bool {
        let Some(asked) = self.view.slash_open.as_ref() else {
            return false;
        };
        if asked.seq == self.slash_seq {
            return false;
        }
        let SlashOpened {
            seq,
            open,
            conversation,
            thread,
        } = asked.clone();
        self.slash_seq = seq;
        let key = composer_key(&conversation, thread.as_deref());
        let in_thread = pane_info(&self.view, Pane::Thread).is_some_and(|p| p.id == key);
        let pane = if in_thread {
            Pane::Thread
        } else {
            Pane::Channel
        };
        self.open_from_slash(open, pane, tx);
        true
    }

    /// Opens what a command from the box of `pane` asked for. Nothing over a dialog.
    pub(super) fn open_from_slash(&mut self, open: SlashOpen, pane: Pane, tx: &mut Tx) {
        if self.shows_signin() || self.modal_open() {
            return;
        }
        match open {
            SlashOpen::Channels => self.open_browser(tx),
            SlashOpen::CreateChannel => self.open_create_channel(tx),
            SlashOpen::Files => self.open_view(ViewKind::Files),
            SlashOpen::People => self.open_people(tx),
            SlashOpen::Snippet => self.open_snippet(pane, tx),
            SlashOpen::Notifications => self.open_bell_from_box(pane),
            SlashOpen::Search(terms) if terms.is_empty() => {
                self.focus_search(false, MenuOpen::Click, tx);
            }
            SlashOpen::Search(terms) => {
                self.search.from = Return::Composer(pane);
                self.set_search_text(terms);
                self.run_search(tx);
            }
            SlashOpen::NewMessage => self.open_new_message(tx),
            SlashOpen::Dms => self.open_view(ViewKind::Dms),
            SlashOpen::Theme => {
                let next = self.settings.appearance.toggled(self.system_dark.get());
                self.pick_appearance(next);
            }
            SlashOpen::Downloads => self.open_downloads_folder(),
            SlashOpen::Drafts => self.open_view(ViewKind::Drafts(DraftsTab::Drafts)),
            SlashOpen::Mentions => self.open_view(ViewKind::Activity(ActivityFilter::Mentions)),
            SlashOpen::Saved => self.open_view(ViewKind::Later(LaterTab::InProgress)),
            SlashOpen::Shortcuts => {
                self.toggle_shortcuts(tx);
            }
            SlashOpen::Feedback => {
                let _ = tx.open_url(FEEDBACK_URL);
            }
        }
    }

    /// The conversation's notification menu, by the header's bell; by the box when a thread
    /// covers the header.
    fn open_bell_from_box(&mut self, pane: Pane) {
        let (Some(channel), Some(bell)) = (self.view.selected.clone(), self.view.bell.clone())
        else {
            return;
        };
        if self.pane_full() {
            let anchor = format!("{}composer-emoji", pane.prefix());
            self.open_bell_menu(channel, bell, &anchor, Placement::TopEnd);
        } else {
            self.open_bell_menu(channel, bell, HEADER_BELL, Placement::BottomEnd);
        }
        // Opened by a key: Enter picks.
        self.menu = self.menu.take().map(Menu::keyed);
    }
}
