//! Preferences > General: the tray (menu bar) icon.

use super::{Prefs, Section, heading, page, rows::switch_row};
use crate::ui::{State, theme::*};
use rune::El;
use slack_core::tray_setting_label;

pub(super) const SECTION: Section = Section {
    label: "General",
    nav: "prefs-nav-general",
    body: "prefs-general",
    pane,
};

fn pane(s: &State, _: &Prefs, t: &Theme, _: bool) -> El {
    let on = s.settings.tray_icon;
    page(12.0).child(heading(t, "General")).child(switch_row(
        "prefs-tray-icon",
        tray_setting_label(cfg!(target_os = "macos")),
        on,
        move |s: &mut State| s.set_tray_icon(!on),
        t,
    ))
}
