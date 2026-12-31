//! The dropdown of people under the To field.

use super::super::{
    State, avatar, bounds, clickable::clickable, fit, pick_list, switcher::appear_now, theme::*,
};
use super::BOX_KEY;
use rune::{El, TextStyle, Tx, col, row, text};
use rune_kit::Placement;
use slack_core::{PersonRow, initial};

const AVATAR: f32 = 28.0;

/// The people under the To field, while a query has matches.
pub(in crate::ui) fn dropdown(s: &State, t: &Theme) -> Option<El> {
    let rows = s.person_rows();
    if rows.is_empty() {
        return None;
    }
    let n = s.new_msg.as_ref()?;
    let selected = n.selected.min(rows.len() - 1);
    // As wide as the field, which is laid out in window points; the overlay is in zoomed ones.
    let width = s.new_msg.as_ref().map_or(0.0, |n| n.field_w) / s.zoom_factor();
    let surface = bounds::surface(col().key("new-message-dropdown"))
        .role("listbox")
        .label("People")
        .w(width)
        .padding(MENU_PAD)
        .radius(SEARCH_DROPDOWN_RADIUS)
        .fill(t.popup_bg)
        .border(TOOLBAR_RING, t.popup_ring)
        .shadow(6.0, 18.0, t.modal_shadow);
    let list = col().w_full().children(
        rows.into_iter()
            .enumerate()
            .map(|(i, p)| person_row(s, p, (i == selected, n.to.focused), t)),
    );
    let surface = surface.child(bounds::scrolling(list));
    let placed = bounds::placed(Placement::BottomStart)
        .gap(4.0)
        .apply(surface, BOX_KEY);
    Some(appear_now(placed))
}

pub(super) fn person_key(id: &str) -> String {
    format!("new-person-{id}")
}

fn person_row(s: &State, p: &PersonRow, (selected, field_focused): (bool, bool), t: &Theme) -> El {
    let tile = avatar::tile(
        s,
        p.avatar.as_ref(),
        initial(&p.name),
        AVATAR,
        z(4.0),
        SECONDARY_FONT,
        (t.badge_text, t.badge_bg),
    );
    let dot = avatar::Dot {
        place: avatar::Place::Pane,
        size: PRESENCE_DOT_LARGE,
        ring: 0.0,
        ring_color: t.popup_bg,
        away_ink: t.text_secondary,
    };
    let mut line = row()
        .key(person_key(&p.id))
        .role("option")
        .label(p.a11y_label())
        .w_full()
        .h(z(36.0))
        .px(MENU_ITEM_PAD_X)
        .gap(z(10.0))
        .radius(MENU_ITEM_RADIUS)
        .center_y()
        .child(
            avatar::with_presence(
                &format!("new-person-{}", p.id),
                tile,
                AVATAR,
                p.presence,
                dot,
                t,
            )
            .a11y_hidden(),
        )
        .child(
            fit::name(
                p.name.clone(),
                TextStyle::new(SIDEBAR_FONT, 700.0),
                t.text_strong,
            )
            .a11y_hidden(),
        );
    if !p.second_name.is_empty() {
        line = line.child(
            text(p.second_name.clone())
                .font(TextStyle::new(SIDEBAR_FONT, 400.0))
                .color(t.text_tertiary)
                .truncate()
                .a11y_hidden(),
        );
    }
    let mut line = pick_list::active_option(line, selected, field_focused);
    if selected {
        line = line.fill(t.hover_pane);
    }
    let person = p.clone();
    // Not focusable: a press must not take the focus from the field.
    clickable(
        line,
        if selected {
            rune::Color::TRANSPARENT
        } else {
            t.hover_pane
        },
        Some(move |s: &mut State, tx: &mut Tx| s.add_chip(&person, tx)),
    )
    .focusable(false)
}
