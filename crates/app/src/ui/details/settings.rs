//! The Settings tab: Channel name (rename), Notifications (the level as radio rows, Mute and
//! hide), Leave channel and, where allowed, "Archive channel for everyone" in red.

use super::about::{card, field, leave_row};
use super::{CARD_RADIUS, Confirm, TEXT_FONT, TEXT_LINE};
use crate::ui::{State, clickable::clickable, theme::*};
use rune::{Color, El, TextStyle, Tx, col, el, row, text};
use slack_core::{Command, DetailsView, Level};

const RADIO: f32 = 18.0;
const RADIO_ROW_H: f32 = 48.0;
const ROW_PAD_X: f32 = 20.0;
const ARCHIVE_H: f32 = 55.0;

pub(super) fn body(s: &State, d: &DetailsView, t: &Theme) -> El {
    let name = field(
        "name",
        "Channel name",
        &d.title,
        "",
        d.can_rename
            .then_some(|s: &mut State, tx: &mut Tx| s.ask_rename(tx)),
        t,
    );
    let mut out = col()
        .w_full()
        .gap(16.0)
        .child(card(vec![name], t))
        .child(heading("Notify you about\u{2026}", t))
        .child(notifications(d, t))
        .child(card(vec![leave_row(s, d, t)], t));
    if d.can_archive {
        out = out.child(card(vec![archive_row(t)], t));
    }
    out
}

fn heading(label: &str, t: &Theme) -> El {
    text(label.to_string())
        .font(TextStyle::new(TEXT_FONT, 700.0).lh(TEXT_LINE))
        .color(t.text_strong)
}

/// All new posts, Just mentions and Mute and hide: one is checked. Muted wins over the level.
fn notifications(d: &DetailsView, t: &Theme) -> El {
    let (muted, level) = (d.notify.muted, d.notify.level);
    let level_row = |key: &str, which: Level| {
        let conversation = d.conversation.clone();
        radio(
            key,
            which.bell_label(),
            !muted && level == which,
            t,
            move |s: &mut State, _: &mut Tx| {
                if muted {
                    s.command(Command::SetMuted {
                        channel: conversation.clone(),
                        muted: false,
                    });
                }
                s.command(Command::SetChannelLevel {
                    channel: conversation.clone(),
                    level: which,
                });
            },
        )
    };
    let conversation = d.conversation.clone();
    card(
        vec![
            level_row("details-level-all", Level::Everything),
            level_row("details-level-mentions", Level::Mentions),
            radio(
                "details-level-mute",
                "Mute and hide",
                muted,
                t,
                move |s: &mut State, _: &mut Tx| {
                    s.command(Command::SetMuted {
                        channel: conversation.clone(),
                        muted: !muted,
                    })
                },
            ),
        ],
        t,
    )
}

/// A radio row: a ring with a dot when checked, and the label.
fn radio(
    key: &str,
    label: &str,
    checked: bool,
    t: &Theme,
    action: impl Fn(&mut State, &mut Tx) + 'static,
) -> El {
    let ring = if checked {
        t.accent_blue
    } else {
        t.checkbox_border
    };
    let dot = el()
        .size(RADIO / 2.0, RADIO / 2.0)
        .radius(RADIO / 4.0)
        .fill(if checked {
            t.accent_blue
        } else {
            Color::TRANSPARENT
        });
    clickable(
        row()
            .key(key.to_string())
            .role("radio")
            .label(label.to_string())
            .checked(checked)
            .w_full()
            .h(RADIO_ROW_H)
            .px(ROW_PAD_X)
            .gap(12.0)
            .center_y()
            .radius(CARD_RADIUS)
            .child(
                row()
                    .size(RADIO, RADIO)
                    .radius(RADIO / 2.0)
                    .border(1.5, ring)
                    .center()
                    .child(dot),
            )
            .child(
                text(label.to_string())
                    .font(TextStyle::new(TEXT_FONT, 400.0).lh(TEXT_LINE))
                    .color(t.text_strong),
            ),
        t.hover_pane,
        Some(action),
    )
}

fn archive_row(t: &Theme) -> El {
    clickable(
        row()
            .key("details-archive")
            .role("button")
            .label("Archive channel for everyone")
            .w_full()
            .h(ARCHIVE_H)
            .px(ROW_PAD_X)
            .center_y()
            .radius(CARD_RADIUS)
            .child(
                text("Archive channel for everyone")
                    .font(TextStyle::new(TEXT_FONT, 700.0).lh(TEXT_LINE))
                    .color(t.danger),
            ),
        t.hover_pane,
        Some(|s: &mut State, tx: &mut Tx| s.ask_details_confirm(Confirm::Archive, tx)),
    )
}
