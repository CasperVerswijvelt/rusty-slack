//! Preferences > Mark as read: what viewing a conversation marks read, and whether marking
//! everything asks first.

use super::{
    Prefs, Section,
    notifications::section,
    page,
    rows::{radio_group, radio_row, switch_row},
};
use crate::ui::{Slot, State, theme::*};
use rune::El;
use slack_core::{Command, OnView, Settings};

pub(super) const SECTION: Section = Section {
    label: "Mark as read",
    nav: "prefs-nav-mark-read",
    body: "prefs-mark-read",
    pane,
};

impl State {
    /// A pick core follows: saved, and every workspace is told.
    pub(in crate::ui) fn set_choices(&mut self, pick: impl FnOnce(&mut Settings)) {
        self.change_settings(pick);
        let choices = self.settings.choices();
        for w in &self.workspaces {
            w.core.send(Command::SetChoices(choices.clone()));
        }
    }

    /// A pick of what viewing marks read: every workspace follows it, and hears again what is
    /// on screen.
    fn set_on_view(&mut self, on_view: OnView) {
        self.set_choices(|set| set.on_view = on_view);
        for w in &mut self.workspaces {
            let others = &mut w.ui.others;
            for win in others.iter_mut().chain([&mut *w.ui.win]) {
                win.open.reported = None;
            }
        }
        self.report_read(self.pane(Slot::Channel));
    }
}

fn pane(s: &State, _: &Prefs, t: &Theme, _: bool) -> El {
    let view = |key, label, on_view: OnView| {
        let pick = move |s: &mut State| s.set_on_view(on_view);
        radio_row(key, label, s.settings.on_view == on_view, pick, t)
    };
    let viewing = section("When I view a channel:", t).child(radio_group(
        "When I view a channel",
        [
            view(
                "prefs-view-left-off",
                "Start me where I left off, and mark the channel read",
                OnView::LeftOff,
            ),
            view(
                "prefs-view-newest",
                "Start me at the newest message, and mark the channel read",
                OnView::Newest,
            ),
            view(
                "prefs-view-unread",
                "Start me at the newest message, but leave unseen messages unread",
                OnView::NewestUnread,
            ),
        ],
    ));
    let ask = s.settings.confirm_mark_all;
    page(22.0).child(viewing).child(switch_row(
        "prefs-confirm-mark-all",
        "Prompt to confirm when marking everything as read",
        ask,
        Some(move |s: &mut State| s.change_settings(|set| set.confirm_mark_all = !ask)),
        None,
        t,
    ))
}
