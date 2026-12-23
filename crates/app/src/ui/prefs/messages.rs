//! Preferences > Messages: how messages are written.

use super::{
    Prefs, Section, heading, page,
    rows::{radio_row, switch_row},
};
use crate::ui::{State, theme::*};
use rune::El;
use slack_core::{Command, HourClock, NameForm, Settings};

pub(super) const SECTION: Section = Section {
    label: "Messages",
    nav: "prefs-nav-messages",
    body: "prefs-messages",
    pane,
};

impl State {
    /// A pick of how labels are written: saved, and every workspace writes them again.
    fn set_display(&mut self, pick: impl FnOnce(&mut Settings)) {
        self.change_settings(pick);
        let display = self.settings.display();
        for w in &self.workspaces {
            w.core.send(Command::SetDisplay(display));
        }
    }
}

fn pane(s: &State, _: &Prefs, t: &Theme, _: bool) -> El {
    let name = |key, label, form: NameForm| {
        let pick = move |s: &mut State| s.set_display(|set| set.names = form);
        radio_row(key, label, s.settings.names == form, pick, t)
    };
    let on = s.settings.clock == HourClock::TwentyFour;
    let other = if on {
        HourClock::Twelve
    } else {
        HourClock::TwentyFour
    };
    page(12.0)
        .child(heading(t, "Names"))
        .child(name("prefs-names-full", "Full names", NameForm::Full))
        .child(name(
            "prefs-names-display",
            "Display names",
            NameForm::Display,
        ))
        .child(heading(t, "Time"))
        .child(switch_row(
            "prefs-clock",
            "Show times with a 24-hour clock",
            on,
            move |s: &mut State| s.set_display(|set| set.clock = other),
            t,
        ))
}
