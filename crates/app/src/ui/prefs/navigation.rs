//! Preferences > Navigation: which tabs the rail shows, and their order. For all workspaces.

use super::{FONT, Prefs, Section, heading, notifications::note, page, rows::switch_row};
use crate::ui::{
    State,
    arrange_drag::{Axis, ListDrag},
    checkbox::checkbox,
    clickable::{DISABLED, clickable},
    motion::Motion,
    rail,
    step_buttons::{step_buttons, stepped},
    theme::*,
};
use rune::{Color, El, TextStyle, Tx, col, icon, row, spacer, text};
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

    /// Says where a button put `tab`, and keeps the focus on a button that works.
    fn tab_moved(&mut self, tab: RailTab, up: bool, tx: &mut Tx) {
        let rows = nav_rows(&self.settings);
        let Some(at) = rows.iter().position(|r| r.tab == tab) else {
            return;
        };
        let done = if up { rows[at].up } else { rows[at].down };
        let place = (at, rows.len());
        let ended = done.is_none();
        if let Some(key) = stepped("nav", tab.id(), tab.label(), place, up, ended, tx) {
            tx.focus(key, true);
        }
    }
}

fn tabs() -> ListDrag {
    ListDrag {
        axis: Axis::Vertical,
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
        let face = tab_face(&rows.find(|r| r.tab == tab)?, t).w_full();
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
        .child(icons_only(s, t))
}

fn icons_only(s: &State, t: &Theme) -> El {
    let on = s.settings.rail_icons_only;
    let toggle = move |s: &mut State| s.change_settings(|set| set.rail_icons_only = !on);
    switch_row(
        "prefs-rail-icons",
        "Show icons only",
        on,
        Some(toggle),
        Some("The names stay in the tooltips."),
        t,
    )
}

/// `e` as the check box of `r`'s tab.
fn as_checkbox(r: &NavRow, e: El) -> El {
    e.key(format!("nav-tab-{}", r.tab.id()))
        .role("checkbox")
        .label(r.tab.label())
        .checked(r.shown)
}

/// Check box, icon and name. Of a tab that cannot be hidden only the box is disabled: its row
/// still moves.
fn tab_face(r: &NavRow, t: &Theme) -> El {
    let tab = r.tab;
    let tick = checkbox(r.shown, BOX, t);
    let tick = if r.can_hide {
        tick
    } else {
        clickable(as_checkbox(r, tick), Color::TRANSPARENT, DISABLED)
    };
    row()
        .h(ROW_H)
        .px(8.0)
        .gap(12.0)
        .center_y()
        .radius(6.0)
        .child(tick)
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
    let face = tab_face(&r, t);
    let toggle = if r.can_hide {
        let press = Some(move |s: &mut State| s.show_tab(tab, !shown));
        let toggle = as_checkbox(&r, face).press_on_return();
        grabbed(s, tab, clickable(toggle, Color::TRANSPARENT, press))
    } else {
        // Nothing in it takes the press: the row has it.
        face
    };
    let to = [r.up, r.down];
    let [up, down] = step_buttons("nav", id, tab.label(), to, t, move |s, to, up, tx| {
        let (anchor, side) = to;
        s.move_tab(tab, anchor, side);
        s.tab_moved(tab, up, tx);
    });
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
        .child(up)
        .child(down)
}
