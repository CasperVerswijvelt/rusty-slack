//! Preferences > Navigation: which tabs the rail shows, and their order. For all workspaces.

use super::{FONT, Prefs, Section, heading, notifications::note, page};
use crate::ui::{
    State, arrange_drag::ListDrag, checkbox::checkbox, clickable::clickable, icons, motion::Motion,
    rail, theme::*,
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
/// The space above each row, which the drop line is drawn in.
const ROW_GAP: f32 = 2.0;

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

fn tabs() -> ListDrag {
    ListDrag {
        name: "rail-tabs".to_string(),
        order: |s| {
            let rows = nav_rows(&s.settings).into_iter();
            rows.map(|r| r.tab.id().to_string()).collect()
        },
        gap: ROW_GAP,
        color: |t| t.accent_blue,
        drop: |s, tab, anchor, side| {
            let rows = nav_rows(&s.settings);
            let find = |id: &str| rows.iter().map(|r| r.tab).find(|t| t.id() == id);
            if let (Some(tab), Some(anchor)) = (find(&tab), find(&anchor)) {
                s.move_tab(tab, anchor, side);
            }
        },
    }
}

/// `e`, of `tab`'s row, grabbed to drag the row. A button in the row keeps its press to itself,
/// so the check box needs this of its own.
fn grabbed(s: &State, tab: RailTab, e: El) -> El {
    tabs().source(s, e, tab.id(), move |s, t| {
        let mut rows = nav_rows(&s.settings).into_iter();
        let shown = rows.find(|r| r.tab == tab)?.shown;
        let face = tab_face(tab, shown, t).w_full();
        Some(face.fill(t.pane_bg).border(1.0, t.popup_ring))
    })
}

fn pane(s: &State, _: &Prefs, t: &Theme, _: bool) -> El {
    let rows = nav_rows(&s.settings).into_iter();
    let rows = rows.map(|r| {
        let (tab, row) = (r.tab, tab_row(s, r, t));
        tabs().target(s, grabbed(s, tab, row), tab.id(), t)
    });
    page(12.0)
        .child(heading(t, "Navigation"))
        .child(note("Configure these tabs in the navigation bar", t))
        .child(col().key("prefs-nav-tabs").w_full().children(rows))
}

/// Check box, icon and name.
fn tab_face(tab: RailTab, shown: bool, t: &Theme) -> El {
    row()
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
}

/// Check box, icon and name, then the up and down buttons.
fn tab_row(s: &State, r: NavRow, t: &Theme) -> El {
    let NavRow { tab, shown, .. } = r;
    let id = tab.id();
    let toggle = tab_face(tab, shown, t)
        .key(format!("nav-tab-{id}"))
        .role("checkbox")
        .label(tab.label())
        .checked(shown)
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
    let toggle = clickable(toggle, Color::TRANSPARENT, press);
    // A disabled one hands its press to the row, unless it takes the drag itself.
    let toggle = if r.can_hide {
        grabbed(s, tab, toggle)
    } else {
        toggle
    };
    row()
        .key(format!("nav-row-{id}"))
        .w_full()
        .h(ROW_H + ROW_GAP)
        .pt(ROW_GAP)
        .center_y()
        .gap(4.0)
        // Rows that swap would cross: they land at once.
        .frame_motion(Motion::size(Motion::INSTANT))
        .child(toggle)
        .child(spacer())
        .child(step("up", &icons::CHEVRON_UP_16, r.up))
        .child(step("down", &icons::CHEVRON_DOWN_16, r.down))
}
