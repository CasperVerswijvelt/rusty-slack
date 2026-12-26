//! The line over a reply also sent to the channel: what its thread's parent says. It opens the
//! thread.

use super::{State, clickable::clickable, theme::*};
use rune::{Color, El, TextStyle, row, text};
use slack_core::MessageRow;

/// The least a press target is high: 24 pt.
const LINE_H: f32 = 24.0;

pub(super) fn line(m: &MessageRow, t: &Theme) -> El {
    let root = m.thread_root().to_string();
    let words = |w: &str, color: Color| {
        text(w.to_string())
            .a11y_hidden()
            .font(TextStyle::new(SECONDARY_FONT, 400.0))
            .color(color)
    };
    let (lead, label) = match &m.root_preview {
        Some(parent) => (
            "replied to a thread: ",
            format!("Replied to a thread: {parent}. Open thread"),
        ),
        None => (
            "replied to a thread",
            "Replied to a thread. Open thread".to_string(),
        ),
    };
    // Without a parent to name, the words themselves are the link.
    let lead_color = match m.root_preview {
        Some(_) => t.text_tertiary,
        None => t.link,
    };
    let target = row()
        .key(format!("thread-line-{}", m.ts))
        .role("link")
        .label(label)
        .shrink()
        .min_w(0.0)
        .h(LINE_H)
        .center_y()
        .radius(z(3.0))
        .child(words(lead, lead_color))
        .children(
            (m.root_preview.as_deref()).map(|p| words(p, t.link).shrink().min_w(0.0).truncate()),
        );
    // The row around it: the link is only as wide as its words.
    row().w_full().min_w(0.0).child(clickable(
        target,
        t.hover_pane,
        Some(move |s: &mut State| s.open_thread(&root)),
    ))
}
