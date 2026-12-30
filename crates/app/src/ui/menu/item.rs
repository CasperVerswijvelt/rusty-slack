//! One row of an open menu.

use super::super::{
    attachments::spans,
    clickable::{DISABLED, clickable},
    icons,
    rail::count_pill,
    tooltip,
};
use super::*;
use rune::{Color, icon, spacer};

pub(super) fn item_el(
    s: &State,
    item: &Item,
    at: (usize, Option<usize>),
    hot: bool,
    t: &Theme,
) -> El {
    if item.header {
        return heading(&item.label, t);
    }
    if item.separator {
        return separator(t);
    }
    let color = match (hot, item.danger) {
        (true, _) => t.send_text,
        (false, true) => t.danger,
        (false, false) => t.text_strong,
    };
    let font = TextStyle::new(SIDEBAR_FONT, 400.0);
    let two_lines = matches!(&item.rich, Some((_, Some(_))));
    let mut line = row()
        .key(item.key.clone())
        .role("menuitem")
        .w_full()
        .px(MENU_ITEM_PAD_X)
        .gap(if item.icon.is_some() {
            MENU_ICON_GAP
        } else {
            z(16.0)
        })
        .radius(MENU_ITEM_RADIUS)
        .center_y()
        .no_focus_ring()
        .children(item.icon.map(|g| icon(g, MENU_ICON).color(color)));
    line = if two_lines {
        line.min_h(MENU_ITEM_H).py(z(4.0))
    } else {
        line.h(MENU_ITEM_H)
    };
    line = match &item.rich {
        None => line.child(text(item.label.clone()).font(font).color(color)),
        Some((words, description)) => {
            let one_line = |list: &[Span], font: TextStyle, color: Color| {
                let lines = spans(s, &slack_core::one_line(list), t).into_iter();
                lines.map(move |e| e.font(font).color(color).max_lines(1))
            };
            let small = TextStyle::new(SIDEBAR_FONT - z(1.0), 400.0);
            let under = if hot { t.send_text } else { t.text_tertiary };
            let column = col()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .children(one_line(words, font, color))
                .children(description.iter().flat_map(|d| one_line(d, small, under)));
            line.child(column)
        }
    };
    if let Some(hint) = &item.hint {
        line = line.child(spacer()).child(
            text(hint.clone())
                .font(TextStyle::new(SIDEBAR_FONT - z(1.0), 400.0))
                .color(if hot { t.send_text } else { t.text_tertiary }),
        );
    }
    if item.count > 0 {
        let badge = count_pill(format!("{}-badge", item.key), item.count, t);
        line = line.child(spacer()).child(badge);
    }
    if let Some(on) = item.checked {
        line = line.role("menuitemcheckbox").checked(on);
    }
    if item.checked == Some(true) {
        // A rich item's column already takes the room.
        if item.rich.is_none() {
            line = line.child(spacer());
        }
        line = line.child(icon(&icons::CHECK, z(12.0)).color(color));
    }
    if !item.sub.is_empty() {
        line = line
            .child(spacer())
            .child(icon(&icons::CHEVRON_RIGHT, z(12.0)).color(if hot {
                t.send_text
            } else {
                t.text_tertiary
            }));
    }
    // One highlight for keys and pointer: a hover moves the key index. Unsourced, Slack menu item
    // highlight: solid `accent_blue` with white text.
    if !item.sub.is_empty() {
        line = line.has_popup(rune::HasPopup::Menu);
    }
    // The keys stay with the menu: a screen reader is on the highlighted item.
    if hot {
        line = line.fill(t.accent_blue).a11y_focused();
    }
    if !item.enabled() {
        let line = clickable(line, Color::TRANSPARENT, DISABLED);
        return match &item.tip {
            Some(tip) => tooltip::tip(line, tip.clone(), Vec::new()),
            None => line,
        };
    }
    let mut line = clickable(
        line,
        Color::TRANSPARENT,
        Some(move |s: &mut State, tx: &mut Tx| s.menu_press(at, tx)),
    );
    if item.secondary.is_some() {
        line = line.on_secondary_press(move |s: &mut State, p, tx: &mut Tx| {
            s.menu_secondary(at, Some((p.x, p.y)), tx)
        });
    }
    line.on_hover_change(move |s: &mut State, inside: bool, _: &mut Tx| {
        if inside {
            s.menu_hover(at);
        }
    })
}
