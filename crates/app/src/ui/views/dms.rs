//! The DMs view: one row per direct message and group DM, newest first. A click opens the
//! conversation. The list is virtual.

use super::{State, count_pill, error_line, loading, message_line, not_ready};
use crate::ui::{avatar, clickable::clickable, theme::*};
use rune::{El, GrowthSpec, Spring, TextStyle, col, el, row, text};
use slack_core::{ChannelKind, Command, DmRow, ViewData, ViewKind, ViewStatus, initial};
use std::borrow::Cow;

/// The view's content and its id: another id fades through.
pub(super) fn body(data: &ViewData, t: &Theme) -> (&'static str, El) {
    let dms = data.dms();
    if dms.is_empty() {
        return match not_ready(data) {
            Some(ViewStatus::Error(msg)) => {
                ("error", error_line("view-error", msg, ViewKind::Dms, t))
            }
            Some(_) => ("loading", loading(t)),
            None => (
                "empty",
                message_line("view-empty", "No direct messages yet", t),
            ),
        };
    }
    let t = *t;
    let growth = GrowthSpec {
        spring: Spring::NONE,
        ..GrowthSpec::default()
    };
    let rows = col()
        .key("dm-rows")
        .w_full()
        .pb(LIST_BOTTOM_PAD)
        .growth(growth)
        .virtual_rows(
            dms.len(),
            VIEW_DM_H,
            |s: &State, i| {
                let key = s
                    .view_state()
                    .view
                    .as_ref()
                    .and_then(|d| d.dms().get(i).map(|r| format!("dm-row-{}", r.id)));
                Cow::Owned(key.unwrap_or_default())
            },
            move |s: &State, i| match s.view_state().view.as_ref().and_then(|d| d.dms().get(i)) {
                Some(r) => line(s, r, &t),
                None => el(),
            },
        );
    ("list", super::list_scroll("view-list").child(rows))
}

/// Avatar with its presence dot, the name and the last message, the time on the right. Bold when
/// unread.
fn line(s: &State, r: &DmRow, t: &Theme) -> El {
    let label = match r.kind {
        ChannelKind::Mpim => r.member_count.to_string(),
        _ => initial(&r.name),
    };
    let tile = avatar::tile(
        s,
        r.avatar.as_ref(),
        label,
        VIEW_DM_AVATAR,
        VIEW_DM_AVATAR_RADIUS,
        BODY_FONT,
        (t.badge_text, t.badge_bg),
    );
    let d = avatar::Dot {
        size: PRESENCE_DOT_LARGE,
        ring: 0.0,
        ring_color: t.pane_bg,
        away_ink: t.text_secondary,
    };
    let face = avatar::with_presence(&r.id, tile, VIEW_DM_AVATAR, r.presence, d, t);
    let weight = if r.unread { 700.0 } else { 400.0 };
    let ink = if r.unread {
        t.text_strong
    } else {
        t.text_secondary
    };
    let mut meta = col().gap(z(4.0)).items_end().child(
        text(r.time_label.clone())
            .font(TextStyle::new(
                TIMESTAMP_FONT,
                if r.unread { 700.0 } else { 400.0 },
            ))
            .color(if r.unread {
                t.text_strong
            } else {
                t.text_tertiary
            }),
    );
    if r.mentions > 0 {
        meta = meta.child(count_pill(
            format!("dm-count-{}", r.id),
            r.mentions,
            t.danger,
            t,
        ));
    }
    let id = r.id.clone();
    let line = row()
        .key(format!("dm-row-{}", r.id))
        .role("button")
        .label(r.name.clone())
        .w_full()
        .h(VIEW_DM_H)
        .px(GUTTER)
        .gap(z(10.0))
        .center_y()
        .child(face)
        .child(
            col()
                .w(0.0)
                .grow(1.0)
                .min_w(0.0)
                .gap(z(2.0))
                .child(
                    text(r.name.clone())
                        .font(TextStyle::new(BODY_FONT, weight))
                        .color(ink)
                        .truncate(),
                )
                .child(
                    text(r.preview.clone())
                        .font(TextStyle::new(SECONDARY_FONT, 400.0))
                        .color(t.text_tertiary)
                        .truncate(),
                ),
        )
        .child(meta);
    clickable(
        line,
        t.row_hover,
        Some(move |s: &mut State| s.command(Command::OpenChannel(id.clone()))),
    )
    .w_full()
}
