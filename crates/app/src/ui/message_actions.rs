//! The hover toolbar of a message row and its More menu (slack-ui.md "Message hover toolbar").
//! The toolbar is built only for the row last hovered (`State::hover_msg`), the one hovered
//! before it (`State::hover_prev`, so it fades out), the focused row and a
//! row whose menu or picker is open, and shown by the row's hover group. It appears at once and
//! fades out over `Motion::SHORT`.

use super::{
    Pane, State,
    clickable::clickable,
    emoji_picker::Target,
    icons,
    menu::{Anchor, Item, Menu},
    motion::Motion,
    saving::{remind_items, save_item},
    theme::*,
};
use rune::{Color, El, Icon, Tx, icon, row};
use rune_kit::Placement;
use slack_core::MessageRow;
use std::time::Duration;

/// Key of the More button of message `ts`.
fn more_key(pane: Pane, ts: &str) -> String {
    format!("{}more-{ts}", pane.prefix())
}

/// The toolbar of row `m`, or `None` for a row that is not sent yet (or is being edited).
/// Add reaction opens the picker, Save toggles Later, More has Remind me and, for yours, Edit and
/// Delete. A thread has no "Reply in thread".
pub(super) fn toolbar(s: &State, m: &MessageRow, t: &Theme, pane: Pane) -> Option<El> {
    let editing = s
        .editing
        .as_ref()
        .is_some_and(|e| e.pane == pane && e.ts == m.ts);
    if m.send_state != slack_core::SendState::Sent || editing {
        return None;
    }
    let ts = m.ts.clone();
    // Built for the hovered or focused row, or one with its menu or picker open: every row
    // building a hidden toolbar costs about 40% of a scroll frame.
    let picking = s.picker.as_ref().is_some_and(|p| p.is_for(pane, &ts));
    let open = s.menu_is_for(pane, &ts);
    let hovered = [&s.hover_msg, &s.hover_prev]
        .into_iter()
        .flatten()
        .any(|(p, t)| *p == pane && *t == ts);
    if !(hovered || picking || open || s.is_message_focused(pane, &ts)) {
        return None;
    }
    let pre = pane.prefix();
    let button = |key: String, label: &'static str, glyph: &'static Icon, ink: Color| {
        row()
            .key(key)
            .role("button")
            .label(label)
            .size(TOOLBAR_BUTTON, TOOLBAR_BUTTON)
            .radius(TOOLBAR_BUTTON_RADIUS)
            .center()
            .child(icon(glyph, TOOLBAR_GLYPH).color(ink))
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
                t.toolbar_glyph,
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
            button(
                format!("reply-{ts}"),
                "Reply in thread",
                &icons::REPLY,
                t.toolbar_glyph,
            ),
            t.hover_pane,
            Some({
                // A broadcast reply opens its parent's thread.
                let root = m.thread_root().to_string();
                move |s: &mut State| s.open_thread(&root)
            }),
        ));
    }
    let saved = m.saved;
    let (label, glyph) = if saved {
        ("Remove from Later", &icons::BOOKMARK_FILLED)
    } else {
        ("Save for later", &icons::BOOKMARK)
    };
    let ink = if saved { t.danger } else { t.toolbar_glyph };
    let save = button(format!("{pre}save-{ts}"), label, glyph, ink);
    group = group.child(clickable(
        save,
        t.hover_pane,
        Some({
            let ts = ts.clone();
            move |s: &mut State| {
                let saved = s.is_saved(pane, &ts);
                if let Some(channel) = s.pane_channel(pane).map(str::to_string) {
                    s.toggle_save(&channel, &ts, saved);
                }
            }
        }),
    ));
    let more = button(more_key(pane, &ts), "More", &icons::MORE, t.toolbar_glyph);
    // Pressed while its menu is open.
    let more = if open { more.fill(t.hover_pane) } else { more };
    group = group.child(clickable(
        more,
        t.hover_pane,
        Some({
            let ts = ts.clone();
            move |s: &mut State| {
                s.msg_focus = None;
                let menu = more_menu(s, pane, &ts);
                s.open_menu(menu);
            }
        }),
    ));
    // Kept while its picker is open.
    if open || picking || s.is_message_focused(pane, &ts) {
        group = group.group_opacity(1.0, 1.0);
    }
    Some(group)
}

/// The More menu of message `ts`: Remind me about this and Save for later (Remove from Later when
/// saved), then Edit message and Delete message for your own. Anchored to the toolbar, so their
/// right edges line up; the gap is the old one from the More button less the toolbar padding.
fn more_menu(s: &State, pane: Pane, ts: &str) -> Menu {
    let channel = s.pane_channel(pane).unwrap_or_default().to_string();
    let reminder = s.message_in(pane, ts).is_some_and(|m| m.reminder);
    let mut items = vec![
        Item::new("menu-remind", "Remind me about this")
            .submenu(remind_items(s, &channel, ts, reminder)),
        save_item(&channel, ts, s.is_saved(pane, ts)),
        {
            let ts = ts.to_string();
            Item::new("menu-pin", s.pin_item_label(pane, &ts))
                .on(move |s: &mut State, _: &mut Tx| s.toggle_pin(pane, &ts))
        },
    ];
    if pane == Pane::Channel {
        let (channel, ts) = (channel.clone(), ts.to_string());
        items.push(
            Item::new("menu-unread", "Mark unread")
                .on(move |s: &mut State, _: &mut Tx| s.mark_unread(&channel, &ts)),
        );
    }
    if s.message_in(pane, ts).is_some_and(|m| m.is_own) {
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
        items.push(Item::separator());
        items.push(Item::new("menu-edit", "Edit message").on(edit));
        items.push(
            Item::new("menu-delete", "Delete message")
                .danger()
                .on(delete),
        );
    }
    Menu::new(
        "message-menu",
        Anchor::Element {
            key: format!("{}actions-{ts}", pane.prefix()),
            placement: Placement::BottomEnd,
            gap: MENU_GAP - TOOLBAR_PAD,
        },
        items,
    )
    .owned_by(pane, ts)
}
