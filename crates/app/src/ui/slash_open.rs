//! What a command asks the app to open (`slack_core::SlashOpen`): each does what its button or
//! shortcut does. A command that archives, removes or notifies everyone asks first, and its
//! yes or no goes back to core.

use super::{Pane, Slot, State, details::Confirm, edit_flow::Return, menu::Menu};
use rune::Tx;
use rune_kit::Placement;
use slack_core::{
    ActivityFilter, Command, DetailsTab, DraftsTab, FEEDBACK_URL, LaterTab, MenuOpen, SlashOpen,
    SlashOpened, ViewKind, ViewState, composer_key,
};

impl State {
    /// A hidden workspace's request is not carried out later, when it shows again. Only a window
    /// of that workspace has its own brought forward.
    pub(super) fn slash_open_hidden(&mut self, view: &ViewState) {
        let asked = view.slash_open.as_ref();
        let Some(asked) = asked.filter(|a| a.seq != self.slash_seq && self.in_main()) else {
            return;
        };
        if asked.open == SlashOpen::MainWindow {
            self.slash_seq = asked.seq;
            self.hand_to_main(|_, _| {});
        } else if self.taking_hidden && self.takes_slash(asked.window.as_deref()) {
            self.slash_seq = asked.seq;
            if asked.open.asks() {
                self.command(Command::SlashAnswer(asked.seq, false));
            }
        }
    }

    /// Answers the question a command asked, if one waits. True when one did.
    pub(super) fn answer_slash(&mut self, yes: bool) -> bool {
        let Some((seq, _)) = self.slash_confirm.take() else {
            return false;
        };
        self.command(Command::SlashAnswer(seq, yes));
        true
    }

    /// The confirm for question `seq`; a no when something else is in the way.
    fn ask_slash(&mut self, seq: u64, what: Confirm, channel: &str, name: &str, tx: &mut Tx) {
        if self.shows_signin() || self.modal_open() {
            self.command(Command::SlashAnswer(seq, false));
            return;
        }
        self.ask_alone(what, channel, name, tx);
        self.slash_confirm = Some((seq, self.view.selected.clone()));
    }

    /// The details form a command asked for, once its details are loaded.
    fn poll_slash_edit(&mut self, tx: &mut Tx) -> bool {
        let Some((conversation, description, _)) = self.slash_edit.clone() else {
            return false;
        };
        let loaded = self.view.details.as_ref().filter(|d| d.loaded);
        let Some(d) = loaded.filter(|d| d.conversation == conversation) else {
            return false;
        };
        let (rename, note) = (d.can_rename, d.can_edit_topic);
        self.slash_edit = None;
        match description {
            true if note => self.ask_note(true, tx),
            false if rename => self.ask_rename(tx),
            _ => return false,
        }
        true
    }

    /// Carries out the last open command, once. True when there was a new one.
    pub(super) fn poll_slash_open(&mut self, tx: &mut Tx) -> bool {
        let edit = self.poll_slash_edit(tx);
        let asked = self.view.slash_open.as_ref();
        let asked = asked.filter(|a| a.seq != self.slash_seq);
        let Some(asked) = asked.filter(|a| self.takes_slash(a.window.as_deref())) else {
            return edit;
        };
        let SlashOpened {
            seq,
            open,
            conversation,
            thread,
            ..
        } = asked.clone();
        self.slash_seq = seq;
        // The box it was typed in. One that is gone still says which conversation is meant.
        let key = composer_key(&conversation, thread.as_deref());
        let typed_in = self
            .box_panes()
            .into_iter()
            .find(|p| self.pane_info(*p).is_some_and(|i| i.id == key));
        let pane = typed_in.unwrap_or_else(|| match &thread {
            Some(root) if self.view_shown() => self.card_pane(&conversation, root),
            _ => self.pane(Slot::Channel),
        });
        match open {
            SlashOpen::ConfirmArchive { name } => {
                self.ask_slash(seq, Confirm::Archive, &conversation, &name, tx);
            }
            SlashOpen::ConfirmRemove { user, person, name } => {
                let what = Confirm::Remove { user, name: person };
                self.ask_slash(seq, what, &conversation, &name, tx);
            }
            SlashOpen::ConfirmSend { title, body } => {
                let what = Confirm::Send { title, body };
                self.ask_slash(seq, what, &conversation, "", tx);
            }
            SlashOpen::EditName => self.open_slash_edit(conversation, false),
            SlashOpen::EditDescription => self.open_slash_edit(conversation, true),
            open => self.open_from_slash(open, pane, tx),
        }
        true
    }

    /// The window in turn is the one a command was sent from: that of channel `sender`, or the
    /// main one, which also takes what a window that closed since had asked.
    pub(super) fn takes_slash(&self, sender: Option<&str>) -> bool {
        let sent = |w: &super::WinUi| sender.is_some() && w.channel.as_deref() == sender;
        match self.in_main() {
            true => !self.others.iter().any(|w| sent(w) && w.native.is_open()),
            false => sent(&self.win),
        }
    }

    fn open_slash_edit(&mut self, conversation: String, description: bool) {
        if !self.in_main() {
            return self.hand_to_main(move |s, _| s.open_slash_edit(conversation, description));
        }
        if !self.modal_open() && self.open_details_for(conversation.clone(), DetailsTab::About) {
            let selected = self.view.selected.clone();
            self.slash_edit = Some((conversation, description, selected));
        }
    }

    /// Opens what a command from the box of `pane` asked for. Nothing over a dialog.
    pub(super) fn open_from_slash(&mut self, open: SlashOpen, pane: Pane, tx: &mut Tx) {
        if self.shows_signin() || self.modal_open() {
            return;
        }
        let here = matches!(
            open,
            SlashOpen::Snippet
                | SlashOpen::Notifications
                | SlashOpen::Theme
                | SlashOpen::Downloads
                | SlashOpen::Feedback
        );
        if !self.in_main() && !here {
            return self.hand_to_main(move |s, tx| s.open_from_slash(open, Pane::CHANNEL, tx));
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
            SlashOpen::LeavePane(_) => self.close_new_message(),
            // `slash_open_hidden` does it.
            SlashOpen::MainWindow => {}
            // `poll_slash_open` carries these out: they need the question's `seq`.
            SlashOpen::ConfirmArchive { .. }
            | SlashOpen::ConfirmRemove { .. }
            | SlashOpen::ConfirmSend { .. }
            | SlashOpen::EditName
            | SlashOpen::EditDescription => {}
        }
    }

    /// The conversation's notification menu, by the header's bell; by the box when a thread
    /// covers the header.
    fn open_bell_from_box(&mut self, pane: Pane) {
        let Some(channel) = self.pane_channel(pane).map(str::to_string) else {
            return;
        };
        // The header is this conversation's only while it is drawn.
        let v = self.conv(pane);
        let selected = v.selected.as_deref() == Some(channel.as_str());
        let bell = match selected {
            true => v.bell.clone(),
            false => self.ws().and_then(|w| w.core.bell(&channel)),
        };
        let Some(bell) = bell else {
            return;
        };
        if self.pane_full() || !selected || !self.conversation_drawn() {
            let anchor = format!("{}composer-emoji", pane.prefix());
            self.open_bell_menu(channel, bell, &anchor, Placement::TopEnd);
        } else {
            let anchor = self.bell_anchor(pane);
            self.open_bell_menu(channel, bell, anchor, Placement::BottomEnd);
        }
        // Opened by a key: Enter picks.
        self.menu = self.menu.take().map(Menu::keyed);
    }
}
