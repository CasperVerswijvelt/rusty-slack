//! Preferences > Accessibility: underlined links, reduce motion and announced messages.

use super::{Prefs, Section, heading, page, rows::switch_row};
use crate::ui::{State, motion::Motion, theme::*};
use rune::El;
use slack_core::Settings;

pub(super) const SECTION: Section = Section {
    label: "Accessibility",
    nav: "prefs-nav-accessibility",
    body: "prefs-accessibility",
    pane,
};

fn pane(s: &State, _: &Prefs, t: &Theme, _: bool) -> El {
    let lined = s.settings.underline_links;
    let system = Motion::system_reduced();
    let own = s.settings.reduce_motion;
    let said = s.settings.announce_messages;
    page(12.0)
        .child(heading(t, "Accessibility"))
        .child(switch_row(
            "prefs-underline-links",
            "Always underline links to websites",
            lined,
            Some(move |s: &mut State| {
                s.change_settings(|s: &mut Settings| s.underline_links = !lined)
            }),
            None,
            t,
        ))
        .child(switch_row(
            "prefs-reduce-motion",
            "Reduce motion",
            system || own,
            (!system).then_some(move |s: &mut State| {
                s.change_settings(|s: &mut Settings| s.reduce_motion = !own)
            }),
            system.then_some("Your system asks for reduced motion."),
            t,
        ))
        .child(switch_row(
            "prefs-announce",
            "Announce incoming messages",
            said,
            Some(move |s: &mut State| {
                s.change_settings(|s: &mut Settings| s.announce_messages = !said)
            }),
            Some("Read aloud by a screen reader."),
            t,
        ))
}
