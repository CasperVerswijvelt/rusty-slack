//! The channel header: presence dot and the conversation's name.

use super::{State, avatar, bookmarks, clickable::clickable, icons, pins, theme::*};
use rune::{El, TextStyle, icon, row, spacer, text};
use slack_core::{ChannelKind, ViewState};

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
        .children(pins::header_button(s, v, t))
        .children(bookmarks::header_add_button(v, t))
}

/// The conversation's name. A channel's is a button that opens its menu (Leave channel).
fn header_name(v: &ViewState, t: &Theme) -> El {
    let title = text(v.channel_title.clone())
        .font(TextStyle::new(CHANNEL_TITLE_FONT, 700.0))
        .color(t.text_strong);
    let channel = v
        .selected
        .as_deref()
        .and_then(|id| v.sections.iter().flat_map(|s| &s.rows).find(|r| r.id == id))
        .filter(|r| matches!(r.kind, ChannelKind::Channel | ChannelKind::PrivateChannel));
    let Some(channel) = channel else {
        return title;
    };
    let id = channel.id.clone();
    let pad = z(5.0);
    clickable(
        row()
            .key("header-name")
            .role("button")
            .label("Channel options")
            .gap(z(4.0))
            .px(pad)
            .py(z(3.0))
            .ml(-pad)
            .radius(MODAL_BUTTON_RADIUS)
            .center_y()
            .child(title)
            .child(icon(&icons::CHEVRON_DOWN, z(10.0)).color(t.text_strong)),
        t.hover_pane,
        Some(move |s: &mut State| s.open_channel_menu(&id)),
    )
}
