//! A tab of the rail, or More: its tile and, unless the rail shows icons only, its caption.

use super::menus::with_rail_menu;
use super::{
    RAIL_ICON, RAIL_ITEM_GAP, RAIL_ITEM_LABEL_FONT, RAIL_ITEM_RADIUS, RAIL_ITEM_TILE, count_badge,
    item_pad_b, item_pitch,
};
use crate::ui::{
    State, clickable::clickable, motion::Motion, rail_icons::Glyph, theme::*, tooltip,
};
use rune::{Color, El, Icon, TextStyle, Transition, Tx, col, el, icon, text};
use slack_core::shortcuts::{self, Action, Platform, WindowAction};
use slack_core::{RailTab, later_item_label, more_item_label, rail_item_label};
use std::time::Duration;

/// A rail item. The selected item is the current place, so it has nothing to press. The tile is
/// the one button; its caption presses the same for the pointer only.
pub(super) struct RailItem {
    label: &'static str,
    glyph: &'static Glyph,
    selected: bool,
    /// What a screen reader says is selected: not More for its open menu.
    current: bool,
    pub(super) pressable: bool,
    press: RailPress,
    /// A red count at the icon's top right; 0 draws none.
    badge: u32,
    /// How much of More's count is reminders due.
    due: u32,
    /// A press opens a menu.
    opens_menu: bool,
}

#[derive(Clone, Copy)]
pub(super) enum RailPress {
    Tab(RailTab),
    More,
}

impl RailItem {
    pub(super) fn new(
        label: &'static str,
        glyph: &'static Glyph,
        selected: bool,
        press: RailPress,
    ) -> Self {
        Self {
            label,
            glyph,
            selected,
            current: selected,
            pressable: !selected,
            press,
            badge: 0,
            due: 0,
            opens_menu: false,
        }
    }

    pub(super) fn badge(mut self, count: u32) -> Self {
        self.badge = count;
        self
    }

    pub(super) fn due(mut self, due: Option<u32>) -> Self {
        self.due = due.unwrap_or(0);
        self
    }

    pub(super) fn current(mut self, current: bool) -> Self {
        self.current = current;
        self
    }

    pub(super) fn opens_menu(mut self) -> Self {
        self.opens_menu = true;
        self
    }

    pub(super) fn view(self, icons_only: bool, t: &Theme) -> El {
        let Self {
            label,
            glyph,
            selected,
            current,
            pressable,
            press,
            badge,
            due,
            opens_menu,
        } = self;
        let action = move |s: &mut State, tx: &mut Tx| match press {
            RailPress::Tab(tab) => s.open_view(tab.view()),
            RailPress::More => {
                // The menu gives the focus back here: a click alone leaves none.
                tx.focus("rail-tile-More", false);
                s.open_more_menu();
            }
        };
        let name = match press {
            RailPress::Tab(RailTab::Later) => later_item_label(label, badge),
            RailPress::More => more_item_label(badge, due),
            _ => rail_item_label(label, badge),
        };
        let mut tile = el()
            .key(format!("rail-tile-{label}"))
            .role("button")
            .label(name)
            .a11y_selected(current)
            // A click leaves the focus where a click on the rail does.
            .keyboard_focus_only()
            .w(RAIL_ITEM_TILE)
            .h(RAIL_ITEM_TILE)
            .radius(RAIL_ITEM_RADIUS)
            .center()
            .child(glyph_stack(glyph, selected, t));
        if opens_menu {
            tile = tile.has_popup(rune::HasPopup::Menu);
        }
        if selected {
            tile = tile.fill(t.rail_selected_tile);
        }
        if badge > 0 {
            tile = tile.child(count_badge(
                format!("rail-{}-badge", label.to_lowercase()),
                badge,
                RAIL_ITEM_BADGE_TOP,
                t,
            ));
        }
        // Without the caption the tooltip says the name and the keys.
        if icons_only {
            tile = tooltip::tip(tile, label, press.keycaps());
        }
        // Tab enters the rail on the open item.
        tile = tile.focus_selected(current);
        if pressable {
            tile = clickable(t.on_frame(tile), t.hover_rail, Some(action)).press_on_return();
        } else {
            tile = t.on_frame(tile).focusable(true);
        }
        let caption = (!icons_only).then(|| {
            let fade = Motion::fade(Motion::SHORT, Duration::ZERO);
            let name = text(label)
                .font(TextStyle::new(RAIL_ITEM_LABEL_FONT, 400.0))
                .color(t.frame_text)
                .transition(Transition::opacity())
                .transition_opacity_motion(fade, fade);
            let name = match pressable {
                true => clickable(name, Color::TRANSPARENT, Some(action)).focusable(false),
                false => name,
            };
            name.a11y_hidden()
        });
        col()
            .key(format!("rail-{label}"))
            .w_full()
            .h(item_pitch(icons_only))
            .center()
            .gap(RAIL_ITEM_GAP)
            .pb(item_pad_b(icons_only))
            .child(with_rail_menu(tile))
            .children(caption)
            .shrink_by(0.0)
    }
}

impl RailPress {
    /// The keys that do what the item does.
    fn keycaps(self) -> Vec<String> {
        let action = match self {
            RailPress::Tab(RailTab::Home) => WindowAction::Home,
            RailPress::Tab(tab) => WindowAction::Tab(tab),
            RailPress::More => WindowAction::More,
        };
        shortcuts::keycaps(Platform::here(), Action::Window(action))
    }
}

/// The outline and the filled glyph, one over the other: selecting fades the one into the other
/// over `SHORT`. An item with one glyph for both (More) draws it once.
fn glyph_stack(g: &Glyph, selected: bool, t: &Theme) -> El {
    let fade = Motion::fade(Motion::SHORT, Duration::ZERO);
    let layer = |ic: &'static Icon, shown: bool| {
        icon(ic, RAIL_ICON)
            .color(t.frame_text)
            .opacity(if shown { 1.0 } else { 0.0 })
            .opacity_motion(fade)
    };
    let stack = el().size(RAIL_ICON, RAIL_ICON);
    if std::ptr::eq(g.outline, g.filled) {
        return stack.child(icon(g.outline, RAIL_ICON).color(t.frame_text));
    }
    stack
        .child(layer(g.outline, !selected))
        .child(layer(g.filled, selected).absolute(0.0, 0.0))
}
