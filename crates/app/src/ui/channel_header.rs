//! The channel header: presence dot and the conversation's name.

use super::{
    State, avatar, bookmarks, clickable::clickable, icons, notify_menu::HEADER_BELL, pins, theme::*,
};
use rune::{El, TextStyle, icon, row, spacer, text};
use slack_core::{BellChoice, DetailsTab, ViewState};

/// The header row of the message pane.
pub(super) fn header(s: &State, v: &ViewState, t: &Theme) -> El {
    row()
        .key("channel-header")
        .w_full()
        .h(CHANNEL_HEADER_H)
        .center_y()
        .pl(CHANNEL_TITLE_INSET)
        .pr(CHANNEL_TITLE_INSET)
        .gap(z(6.0))
        .children(
            v.selected_presence
                .zip(v.selected.as_deref())
                .map(|(p, id)| {
                    let d = avatar::Dot {
                        size: HEADER_DOT,
                        ring: 0.0,
                        ring_color: t.pane_bg,
                        away_ink: t.text_secondary,
                    };
                    avatar::dot(&format!("header-{id}"), p, d, t)
                }),
        )
        .child(header_name(v, t))
        .child(spacer())
        .children(bell_button(v, t))
        .children(pins::header_button(s, v, t))
        .children(bookmarks::header_add_button(v, t))
}

/// The conversation's name: a button that opens its details (Cmd+Shift+I does the same).
fn header_name(v: &ViewState, t: &Theme) -> El {
    let title = text(v.channel_title.clone())
        .font(TextStyle::new(CHANNEL_TITLE_FONT, 700.0))
        .color(t.text_strong);
    if v.selected.is_none() {
        return title;
    }
    let pad = z(5.0);
    clickable(
        row()
            .key("header-name")
            .role("button")
            .label("Conversation details")
            .gap(z(4.0))
            .px(pad)
            .py(z(3.0))
            .ml(-pad)
            .radius(MODAL_BUTTON_RADIUS)
            .center_y()
            .child(title)
            .child(icon(&icons::CHEVRON_DOWN, z(10.0)).color(t.text_strong)),
        t.hover_pane,
        Some(|s: &mut State| s.open_details(DetailsTab::About)),
    )
}

/// The bell: opens the conversation's notification menu. Shown once its bell is known.
fn bell_button(v: &ViewState, t: &Theme) -> Option<El> {
    let glyph = match v.bell.as_ref()?.choice() {
        BellChoice::AllNewPosts => &icons::BELL,
        BellChoice::JustMentions => &icons::BELL_AT,
        BellChoice::MuteAndHide => &icons::BELL_OFF,
    };
    Some(clickable(
        row()
            .key(HEADER_BELL)
            .role("button")
            .label("Notifications")
            .has_popup(rune::HasPopup::Menu)
            .size(z(28.0), z(28.0))
            .radius(MODAL_BUTTON_RADIUS)
            .center()
            .child(icon(glyph, z(16.0)).color(t.toolbar_glyph)),
        t.hover_pane,
        Some(|s: &mut State| s.open_header_bell()),
    ))
}
