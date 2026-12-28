//! The bar under a thread's parent: who replied, how often and when last. It opens the thread.

use super::{Pane, State, avatar, clickable::clickable, motion::Motion, theme::*};
use rune::{Color, El, TextStyle, col, row, text};
use slack_core::{MessageRow, reply_label};
use std::time::Duration;

const FACE: f32 = z(24.0);
const FACE_RADIUS: f32 = z(5.0);
const FACE_FONT: f32 = z(11.0);
const FACE_GAP: f32 = z(4.0);
// Sizes that come out whole, so a row with a bar is a whole number of points high.
const PAD_X: f32 = z(4.8);
const PAD_Y: f32 = z(3.2);
const GAP: f32 = z(8.0);
const RADIUS: f32 = z(6.0);
const LINE_H: f32 = z(18.0);
const MAX_W: f32 = z(600.0);

/// Under the pointer or the keyboard focus it gets a box, and "View thread" takes the place of
/// the last reply's time: both lie in one slot, so nothing moves. In a narrow column the faces
/// give way first, then the words after the count are cut; the count stays whole.
pub(super) fn bar(s: &State, m: &MessageRow, pane: Pane, t: &Theme) -> El {
    let ts = m.ts.clone();
    let fade = Motion::fade(Motion::SHORT, Duration::ZERO);
    let faces = m.repliers.iter().map(|r| {
        avatar::tile(
            s,
            r.avatar.as_ref(),
            r.initial.clone(),
            FACE,
            FACE_RADIUS,
            FACE_FONT,
            (t.badge_text, t.badge_bg),
        )
    });
    let words = |w: String| {
        text(w)
            .font(TextStyle::new(SECONDARY_FONT, 400.0))
            .color(t.text_secondary)
            .truncate()
    };
    let slot = col()
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .h(LINE_H)
        .children(m.last_reply_label(s.today).map(|last| {
            words(last)
                .key(format!("replies-last-{}", m.ts))
                .group_opacity(1.0, 0.0)
                .group_motion(fade, fade)
        }))
        .child(
            words("View thread".to_string())
                .key(format!("replies-view-{}", m.ts))
                .pin(Some(0.0), Some(0.0), Some(0.0), None)
                .group_opacity(0.0, 1.0)
                .group_motion(fade, fade),
        );
    let face_strip = (!m.repliers.is_empty()).then(|| {
        row()
            .shrink()
            .min_w(0.0)
            .clip_soft(0.0)
            .gap(FACE_GAP)
            .children(faces)
    });
    let drawn = row()
        .a11y_hidden()
        .w_full()
        .center_y()
        .gap(GAP)
        .px(PAD_X)
        .py(PAD_Y)
        .radius(RADIUS)
        .border(1.0, Color::TRANSPARENT)
        .group_border(t.divider)
        .group_fill(t.pane_bg)
        .group_motion(fade, fade)
        .children(face_strip)
        .child(
            text(reply_label(m.reply_count))
                .key(format!("replies-count-{}", m.ts))
                .font(TextStyle::new(SECONDARY_FONT, 700.0))
                .color(t.link),
        )
        .child(slot);
    let target = row()
        .key(format!("replies-{}", m.ts))
        .role("button")
        .label(m.reply_bar_label(s.today))
        .w_full()
        .max_w(MAX_W)
        .mt(PAD_Y)
        .ml(-PAD_X)
        .radius(RADIUS)
        .hover_group()
        .child(drawn);
    clickable(
        target,
        Color::TRANSPARENT,
        Some(move |s: &mut State| s.open_thread(pane, &ts)),
    )
}
