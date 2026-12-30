//! The rows around the composer box: the scheduled note above it, the "Also send" row in a reply
//! box and the typing line under it.

use super::{
    Pane, State, checkbox,
    clickable::{clickable, roomy_line, tall},
    motion::Motion,
    switcher::appear_now,
    theme::*,
};
use rune::{El, Span, TextStyle, col, rich, row, text};
use slack_core::ViewKind;

/// "N scheduled messages · See all" above the box (D23): its slot grows from nothing and back over
/// `Motion::MEDIUM`. "See all" opens the Scheduled view.
pub(super) fn scheduled_note(count: usize, t: &Theme) -> El {
    let note = (count > 0 && slack_core::SCHEDULING_AVAILABLE).then(|| {
        let plural = if count == 1 { "message" } else { "messages" };
        row()
            .key("scheduled-note")
            .w_full()
            .h(COMPOSER_NOTE_H)
            .px(COMPOSER_INSET)
            .center_y()
            .child(
                text(format!("{count} scheduled {plural} \u{b7} "))
                    .font(TextStyle::new(SECONDARY_FONT, 400.0))
                    .color(t.text_secondary),
            )
            .child(clickable(
                row()
                    .key("scheduled-see-all")
                    .role("button")
                    .label("See all")
                    .child(
                        text("See all")
                            .font(TextStyle::new(SECONDARY_FONT, 400.0))
                            .color(t.link),
                    ),
                t.hover_pane,
                Some(|s: &mut State| s.open_view(ViewKind::Scheduled)),
            ))
    });
    col()
        .key("scheduled-note-slot")
        .w_full()
        .frame_motion(Motion::size(Motion::MEDIUM))
        .children(note)
}

/// The fixed row under the box, `h` tall, reaching the pane's bottom edge: "Ana is typing…" in
/// regular weight and the secondary colour, its cap top to baseline centred vertically in the
/// row, left aligned with the composer text. The line shows at once and fades out over `SHORT`.
pub(super) fn typing_row(pre: &str, line: Option<String>, h: f32, t: &Theme) -> El {
    row()
        .key(format!("{pre}typing-row"))
        .w_full()
        .h(h)
        .px(COMPOSER_INSET)
        .pt(TYPING_CAP_NUDGE)
        .center_y()
        .children(line.map(|l| {
            appear_now(
                rich(l, Vec::<Span>::new())
                    .key(format!("{pre}typing-line"))
                    .font(TextStyle::new(TYPING_FONT, 400.0))
                    .color(t.text_secondary)
                    .truncate(),
            )
        }))
}

/// The "Also send ..." checkbox row of a reply composer (slack-ui.md "Thread reply composer and
/// checkbox row"). The label comes from `slack-core`; the channel name after it is bold.
pub(super) fn also_send_row(
    pane: Pane,
    checked: bool,
    label: &str,
    target: Option<&str>,
    t: &Theme,
) -> El {
    let full = format!("{label}{}", target.unwrap_or_default());
    let bold = target.map(|_| Span::new(label.len(), full.len()).bold());
    let boxed = checkbox::checkbox(checked, CHECKBOX, t);
    // The hover covers the box and the label only, not the row.
    let target = roomy_line(
        row()
            .key(format!("{}broadcast", pane.prefix()))
            .role("checkbox")
            .label(full.clone())
            .checked(checked)
            .max_w_full(),
        row().gap(CHECKBOX_GAP).center_y().child(boxed).child(
            rich(full, bold.into_iter().collect())
                .font(TextStyle::new(CHECKBOX_LABEL_FONT, 400.0))
                .color(t.text_secondary)
                .truncate(),
        ),
        tall(),
        CHECKBOX_RADIUS,
        t.hover_pane,
        // The focus goes back to the reply field, so Enter still sends. Files go along (#54).
        Some(move |s: &mut State| {
            let ui = s.conv_ui_mut(pane);
            let sends = ui.broadcast(pane.slot);
            *sends = !*sends;
            s.focus_composer(pane);
        }),
    );
    row()
        .w_full()
        .px(COMPOSER_INSET)
        .pt(CHECKBOX_ROW_PAD_TOP)
        .pb(CHECKBOX_ROW_PAD_BOTTOM)
        .child(target)
}
