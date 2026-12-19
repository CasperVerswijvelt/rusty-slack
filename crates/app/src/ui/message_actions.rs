//! The hover toolbar of a message row and its More menu (slack-ui.md "Message hover toolbar").
//! The toolbar is part of every sent row and shown by the row's hover group: hovering changes no
//! state and rebuilds no row. It appears at once and fades out over `Motion::SHORT`.

use super::{
    Pane, State,
    clickable::clickable,
    emoji_picker::Target,
    icons,
    menu::{Anchor, Item, Menu},
    motion::Motion,
    theme::*,
};
use rune::{El, Icon, Tx, icon, row};
use rune_kit::Placement;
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
    let open = s.menu_is_for(pane, &ts);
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
                    s.open_menu(more_menu(pane, &ts));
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

/// The More menu of your message `ts`: Edit message and Delete message. Anchored to the
/// toolbar, so their right edges line up; the gap is the old one from the More button less the
/// toolbar padding.
fn more_menu(pane: Pane, ts: &str) -> Menu {
    let edit = {
        let ts = ts.to_string();
        move |s: &mut State, tx: &mut Tx| s.start_edit(pane, &ts, tx)
    };
    let delete = {
        let ts = ts.to_string();
        move |s: &mut State, tx: &mut Tx| {
            if let Some(channel) = s.view_state().selected.clone() {
                s.ask_delete(pane, channel, ts.clone(), tx);
            }
        }
    };
    Menu::new(
        "message-menu",
        Anchor::Element {
            key: format!("{}actions-{ts}", pane.prefix()),
            placement: Placement::BottomEnd,
            gap: MENU_GAP - TOOLBAR_PAD,
        },
        vec![
            Item::new("menu-edit", "Edit message").on(edit),
            Item::new("menu-delete", "Delete message")
                .danger()
                .on(delete),
        ],
    )
    .owned_by(pane, ts)
}
