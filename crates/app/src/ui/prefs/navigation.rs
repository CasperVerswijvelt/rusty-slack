//! Preferences > Navigation: which tabs the rail shows, and their order. For all workspaces.

use super::{FONT, Prefs, Section, heading, notifications::note, page};
use crate::ui::{
    State, checkbox::checkbox, clickable::clickable, icons, motion::Motion, rail, theme::*,
};
use rune::{Color, El, Icon, TextStyle, col, icon, row, spacer, text};
use slack_core::arrange::Side;
use slack_core::{NavRow, RailTab, nav_rows, set_tab_shown};

pub(super) const SECTION: Section = Section {
    label: "Navigation",
    nav: "prefs-nav-navigation",
    body: "prefs-navigation",
    pane,
};

const BOX: f32 = 16.0;
const GLYPH: f32 = 20.0;
const ROW_H: f32 = 34.0;
const BUTTON: f32 = 28.0;

impl State {
    /// Shows `tab` on the rail, or lists it under More.
    fn show_tab(&mut self, tab: RailTab, shown: bool) {
        self.change_settings(|s| set_tab_shown(s, tab, shown));
    }

    /// Puts `tab` next to `anchor`.
    fn move_tab(&mut self, tab: RailTab, anchor: RailTab, side: Side) {
        self.change_settings(|s| slack_core::move_tab(s, tab, anchor, side));
    }
}

fn pane(s: &State, _: &Prefs, t: &Theme, _: bool) -> El {
    let rows = nav_rows(&s.settings).into_iter().map(|r| tab_row(r, t));
    page(12.0)
        .child(heading(t, "Navigation"))
        .child(note("Configure these tabs in the navigation bar", t))
        .child(col().key("prefs-nav-tabs").w_full().gap(2.0).children(rows))
}

/// Check box, icon and name, then the up and down buttons.
fn tab_row(r: NavRow, t: &Theme) -> El {
    let NavRow { tab, shown, .. } = r;
    let id = tab.id();
    let toggle = row()
        .key(format!("nav-tab-{id}"))
        .role("checkbox")
        .label(tab.label())
        .checked(shown)
        .h(ROW_H)
        .px(8.0)
        .gap(12.0)
        .center_y()
        .radius(6.0)
        .child(checkbox(shown, BOX, t))
        .child(icon(rail::glyph(tab).outline, GLYPH).color(t.text_strong))
        .child(
            text(tab.label())
                .font(TextStyle::new(FONT, 400.0))
                .color(t.text_strong),
        )
        .press_on_return();
    let press = r
        .can_hide
        .then_some(move |s: &mut State| s.show_tab(tab, !shown));
    let step = |way: &str, glyph: &'static Icon, to: Option<(RailTab, Side)>| {
        let words = format!("Move {} {way}", tab.label());
        let button = row()
            .key(format!("nav-{way}-{id}"))
            .role("button")
            .label(words.clone())
            .help(words)
            .size(BUTTON, BUTTON)
            .radius(TOOLBAR_BUTTON_RADIUS)
            .center()
            .child(icon(glyph, 16.0).color(t.toolbar_glyph))
            .press_on_return();
        let press = to.map(|(anchor, side)| move |s: &mut State| s.move_tab(tab, anchor, side));
        clickable(button, t.hover_pane, press)
    };
    row()
        .key(format!("nav-row-{id}"))
        .w_full()
        .center_y()
        .gap(4.0)
        // Rows that swap would cross: they land at once.
        .frame_motion(Motion::size(Motion::INSTANT))
        .child(clickable(toggle, Color::TRANSPARENT, press))
        .child(spacer())
        .child(step("up", &icons::CHEVRON_UP_16, r.up))
        .child(step("down", &icons::CHEVRON_DOWN_16, r.down))
}
