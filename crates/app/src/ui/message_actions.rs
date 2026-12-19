//! The hover toolbar of a message row and its More menu (slack-ui.md "Message hover toolbar").
//! The toolbar is part of every sent row and shown by the row's hover group: hovering changes no
//! state and rebuilds no row. It appears at once and fades out over `Motion::SHORT`.

use super::{
    Pane, State, clickable::clickable, emoji_picker::Target, icons, motion::Motion,
    switcher::appear_now, theme::*,
};
use rune::{El, Icon, TextStyle, Tx, col, icon, row, text};
use rune_kit::{FloatingPlacement, Placement};
use slack_core::MessageRow;
use std::time::Duration;

/// Key of the More button of message `ts`.
fn more_key(pane: Pane, ts: &str) -> String {
    format!("{}more-{ts}", pane.prefix())
}

/// The toolbar of row `m`, or `None` for a row that is not sent yet (or is being edited).
/// Add reaction opens the picker; More is yours only. A thread has no "Reply in thread".
pub(super) fn toolbar(s: &State, m: &MessageRow, t: &Theme, pane: Pane) -> Option<El> {
    let editing = s
        .editing
        .as_ref()
        .is_some_and(|e| e.pane == pane && e.ts == m.ts);
    if m.send_state != slack_core::SendState::Sent || editing {
        return None;
    }
    let ts = m.ts.clone();
    let pre = pane.prefix();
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
        .key(format!("{pre}actions-{ts}"))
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
            button(
                format!("{pre}react-{ts}"),
                "Add reaction",
                &icons::EMOJI_ADD,
            ),
            t.hover_pane,
            Some({
                let ts = ts.clone();
                move |s: &mut State, tx: &mut Tx| {
                    let target = Target::Message {
                        pane,
                        ts: ts.clone(),
                    };
                    s.open_picker(target, format!("{}react-{ts}", pane.prefix()), tx)
                }
            }),
        ));
    if pane == Pane::Channel {
        group = group.child(clickable(
            button(format!("reply-{ts}"), "Reply in thread", &icons::REPLY),
            t.hover_pane,
            Some({
                // A broadcast reply opens its parent's thread.
                let root = m.thread_root().to_string();
                move |s: &mut State| s.open_thread(&root)
            }),
        ));
    }
    let open = s.menu.as_ref().is_some_and(|m| m.0 == pane && m.1 == ts);
    if m.is_own {
        let more = button(more_key(pane, &ts), "More", &icons::MORE);
        // Pressed while its menu is open.
        let more = if open { more.fill(t.hover_pane) } else { more };
        group = group.child(clickable(
            more,
            t.hover_pane,
            Some({
                let ts = ts.clone();
                move |s: &mut State| {
                    s.msg_focus = None;
                    s.menu = Some((pane, ts.clone()));
                }
            }),
        ));
    }
    // Kept while its picker is open.
    let picking = s.picker.as_ref().is_some_and(|p| p.is_for(pane, &ts));
    if open || picking || s.is_message_focused(pane, &ts) {
        group = group.group_opacity(1.0, 1.0);
    }
    Some(group)
}

/// The More menu, while one is open: Edit message and Delete message.
pub(super) fn menu(s: &State, t: &Theme) -> Option<El> {
    let (pane, ts) = s.menu.clone()?;
    let item =
        |key: &str, label: &'static str, color, action: fn(&mut State, &mut Tx, Pane, &str)| {
            let ts = ts.clone();
            clickable(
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
                Some(move |s: &mut State, tx: &mut Tx| action(s, tx, pane, &ts)),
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
            |s, tx, pane, ts| s.start_edit(pane, ts, tx),
        ))
        .child(item(
            "menu-delete",
            "Delete message",
            t.danger,
            |s, tx, pane, ts| {
                if let Some(channel) = s.view_state().selected.clone() {
                    s.ask_delete(pane, channel, ts.to_string(), tx);
                }
            },
        ))
        // Esc and a press outside close it.
        .modal(true, |s: &mut State| s.menu = None);
    let placed = FloatingPlacement::new(Placement::BottomEnd)
        // Anchored to the toolbar, so its right edges line up; the gap is the old one from the
        // More button less the toolbar padding.
        .gap(MENU_GAP - TOOLBAR_PAD)
        .apply(surface, &format!("{}actions-{ts}", pane.prefix()));
    Some(appear_now(placed))
}
