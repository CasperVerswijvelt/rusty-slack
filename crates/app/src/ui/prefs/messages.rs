//! Preferences > Messages: how messages are written.

use super::{Prefs, Section, heading, page, rows::switch_row};
use crate::ui::{State, theme::*};
use rune::El;
use slack_core::{Command, HourClock, Settings};

pub(super) const SECTION: Section = Section {
    label: "Messages",
    nav: "prefs-nav-messages",
    body: "prefs-messages",
    pane,
};

impl State {
    /// The 12 or 24-hour clock: saved, and every workspace writes its times again.
    fn set_clock(&mut self, clock: HourClock) {
        self.change_settings(|s: &mut Settings| s.clock = clock);
        let display = self.settings.display();
        for w in &self.workspaces {
            w.core.send(Command::SetDisplay(display));
        }
    }
}

fn pane(s: &State, _: &Prefs, t: &Theme, _: bool) -> El {
    let on = s.settings.clock == HourClock::TwentyFour;
    let other = if on {
        HourClock::Twelve
    } else {
        HourClock::TwentyFour
    };
    page(12.0).child(heading(t, "Time")).child(switch_row(
        "prefs-clock",
        "Show times with a 24-hour clock",
        on,
        move |s: &mut State| s.set_clock(other),
        t,
    ))
}
