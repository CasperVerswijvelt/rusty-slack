//! The hover toolbar of a message row and its More menu (slack-ui.md "Message hover toolbar").
//! The toolbar is part of every sent row and shown by the row's hover group: hovering changes no
//! state and rebuilds no row. It appears at once and fades out over `Motion::SHORT`.

use super::{
    State,
    clickable::{DISABLED, clickable, clickable_tx},
    icons,
    motion::Motion,
    switcher::appear_now,
    theme::*,
};
use rune::{El, Icon, TextStyle, Tx, col, icon, row, text};
use rune_kit::{FloatingPlacement, Placement};
use slack_core::MessageRow;
use std::time::Duration;

/// Key of the More button of message `ts`.
fn more_key(ts: &str) -> String {
    format!("more-{ts}")
}

/// The toolbar of row `m`, or `None` for a row that is not sent yet (or is being edited).
/// Add reaction waits for the picker (A5); More is yours only.
pub(super) fn toolbar(s: &State, m: &MessageRow, t: &Theme) -> Option<El> {
    if m.send_state != slack_core::SendState::Sent || s.editing() == Some(m.ts.as_str()) {
        return None;
    }
    let ts = m.ts.clone();
    let button = |key: String, label: &'static str, glyph: &'static Icon| {
        row()
            .key(key)
            .role("button")
            .label(label)
            .size(TOOLBAR_BUTTON, TOOLBAR_BUTTON)
            .radius(TOOLBAR_BUTTON_RADIUS)
            .center()
            .child(icon(glyph, TOOLBAR_GLYPH).color(t.toolbar_glyph))
    };
    // A continuation row has no header line to overlap, so the group sits higher.
    let top = if m.show_header {
        TOOLBAR_TOP
    } else {
        TOOLBAR_TOP_CONTINUATION
    };
    let mut group = row()
        .key(format!("actions-{ts}"))
        .pin(None, Some(-top), Some(TOOLBAR_RIGHT), None)
        .padding(TOOLBAR_PAD)
        .radius(TOOLBAR_RADIUS)
        .fill(t.popup_bg)
        .border(TOOLBAR_RING, t.popup_ring)
        // Shown by the row's hover; kept while its menu is open.
        .group_opacity(0.0, 1.0)
        .group_motion(
            Motion::fade(Motion::INSTANT, Duration::ZERO),
            Motion::fade(Motion::SHORT, Duration::ZERO),
        )
        .child(clickable(
            button(format!("react-{ts}"), "Add reaction", &icons::EMOJI_ADD),
            t.hover_pane,
            DISABLED,
        ))
        .child(clickable(
            button(format!("reply-{ts}"), "Reply in thread", &icons::REPLY),
            t.hover_pane,
            Some({
                let ts = ts.clone();
                move |s: &mut State| s.open_thread(&ts)
            }),
        ));
    if m.is_own {
        let more = button(more_key(&ts), "More", &icons::MORE);
        // Pressed while its menu is open.
        let more = if s.menu.as_deref() == Some(ts.as_str()) {
            more.fill(t.hover_pane)
        } else {
            more
        };
        group = group.child(clickable(
            more,
            t.hover_pane,
            Some({
                let ts = ts.clone();
                move |s: &mut State| s.menu = Some(ts.clone())
            }),
        ));
    }
    if s.menu.as_deref() == Some(ts.as_str()) {
        group = group.group_opacity(1.0, 1.0);
    }
    Some(group)
}

/// The More menu, while one is open: Edit message and Delete message.
pub(super) fn menu(s: &State, t: &Theme) -> Option<El> {
    let ts = s.menu.clone()?;
    let item = |key: &str, label: &'static str, color, action: fn(&mut State, &mut Tx, &str)| {
        let ts = ts.clone();
        clickable_tx(
            row()
                .key(key.to_string())
                .role("menuitem")
                .w_full()
                .h(MENU_ITEM_H)
                .px(MENU_ITEM_PAD_X)
                .radius(MENU_ITEM_RADIUS)
                .center_y()
                .child(
                    text(label)
                        .font(TextStyle::new(SIDEBAR_FONT, 400.0))
                        .color(color),
                ),
            t.hover_pane,
            Some(move |s: &mut State, tx: &mut Tx| action(s, tx, &ts)),
        )
    };
    let surface = col()
        .key("message-menu")
        .role("menu")
        .min_w(MENU_MIN_W)
        .padding(MENU_PAD)
        .radius(MENU_RADIUS)
        .fill(t.popup_bg)
        .border(TOOLBAR_RING, t.popup_ring)
        .child(item(
            "menu-edit",
            "Edit message",
            t.text_strong,
            |s, tx, ts| s.start_edit(ts, tx),
        ))
        .child(item(
            "menu-delete",
            "Delete message",
            t.danger,
            |s, tx, ts| {
                if let Some(channel) = s.view_state().selected.clone() {
                    s.ask_delete(channel, ts.to_string(), tx);
                }
            },
        ))
        // Esc and a press outside close it.
        .modal(true, |s: &mut State| s.menu = None);
    let placed = FloatingPlacement::new(Placement::BottomEnd)
        // Anchored to the toolbar, so its right edges line up; the gap is the old one from the
        // More button less the toolbar padding.
        .gap(MENU_GAP - TOOLBAR_PAD)
        .apply(surface, &format!("actions-{ts}"));
    Some(appear_now(placed))
}
