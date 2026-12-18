//! The channel composer: box, formatting strip (drawn disabled), input, bottom row. Numbers in
//! `slack-ui.md` ("Composer (channel)", "Composer send button"). The text lives in `State`, one
//! `TextEdit` per conversation; what to send and whether Send is enabled come from `slack-core`.

use super::{
    State,
    clickable::{DISABLED, clickable, clickable_tx},
    icons,
    motion::Motion,
    switcher::instant,
    theme::*,
};
use rune::{
    El, Icon, Key, KeyEvent, Mods, Span, TextEdit, TextStyle, Tx, auto_grow, col, edit_access, el,
    icon, rich, row, spacer, text_input,
};
use slack_core::encode_outgoing;

/// The formatting strip in its groups 5|3|4, 12 icons (slack-ui.md "Composer (channel)"), all
/// disabled. The paragraph icon carries a small chevron.
static STRIP: [&[(&str, &Icon)]; 3] = [
    &[
        ("bold", &icons::BOLD),
        ("italic", &icons::ITALIC),
        ("underline", &icons::UNDERLINE),
        ("strike", &icons::STRIKE),
        ("paragraph", &icons::PARAGRAPH),
    ],
    &[
        ("link", &icons::LINK),
        ("ordered", &icons::LIST_ORDERED),
        ("bullet", &icons::LIST_BULLET),
    ],
    &[
        ("quote", &icons::QUOTE),
        ("code", &icons::CODE),
        ("code-block", &icons::CODE_BLOCK),
        ("block", &icons::BLOCK),
    ],
];

/// The composer of the open conversation, `None` while none is open.
pub(super) fn view(s: &State, t: &Theme) -> Option<El> {
    let v = s.view_state();
    let id = v.selected.as_deref()?;
    let fallback;
    let edit = match s.composers.get(id) {
        Some(e) => e,
        None => {
            fallback = TextEdit::default();
            &fallback
        }
    };
    let can_send = encode_outgoing(&edit.text).is_some();

    let channel = id.to_string();
    let field = text_input(edit, TextStyle::new(BODY_FONT, 400.0).lh(BODY_LINE_H))
        .key("composer-input")
        .color(t.text_body)
        .placeholder(v.composer_placeholder.clone(), t.text_tertiary)
        .no_focus_ring()
        .label(format!("Message {}", v.channel_title))
        // Up in an empty composer edits your newest message. Esc keeps the focus; in an empty
        // composer it marks the conversation read.
        .on_key_preview(|s: &mut State, ev: &KeyEvent, tx: &mut Tx| {
            if ev.key == Key::Escape && ev.mods == Mods::NONE {
                s.mark_read_on_esc();
                return true;
            }
            let up = ev.key == Key::Up && ev.mods == Mods::NONE;
            if up && s.composer_text().is_empty() && s.view_state().last_own_ts.is_some() {
                s.edit_last_own(tx);
                return true;
            }
            false
        })
        .on_edit(edit_access(move |s: &mut State| s.composer_mut(&channel)))
        .on_submit(|s: &mut State, tx: &mut Tx| s.submit_composer(tx));
    let input = col()
        .w_full()
        .px(COMPOSER_INSET)
        .py(COMPOSER_INPUT_PAD_Y)
        .child(auto_grow(field, 1, COMPOSER_MAX_LINES).frame_motion(Motion::size(Motion::MEDIUM)));

    let boxed = col()
        .key("composer")
        .w_full()
        .radius(COMPOSER_RADIUS)
        .border(HAIRLINE, t.composer_border)
        .fill(t.pane_bg_raised)
        .focus_within_ring(z(0.8), 0.0, t.accent_blue)
        .frame_motion(Motion::size(Motion::MEDIUM))
        .child(strip(t))
        .child(input)
        .child(bottom_row(t, can_send));
    let outer = col()
        .w_full()
        .px(COMPOSER_MARGIN_X)
        .pb(COMPOSER_MARGIN_B)
        .child(boxed);
    // Another conversation brings its own composer, whole, with no swap.
    Some(instant(format!("composer-{id}"), outer).w_full())
}

fn strip(t: &Theme) -> El {
    let mut r = row()
        .w_full()
        .h(COMPOSER_STRIP_H)
        .pl(COMPOSER_STRIP_PAD_L)
        .pr(COMPOSER_INSET)
        .gap(COMPOSER_STRIP_GAP)
        .center_y();
    for (i, group) in STRIP.iter().enumerate() {
        if i > 0 {
            r = r.child(separator(t));
        }
        r = r.children(group.iter().map(|(name, glyph)| {
            let mut b = row()
                .key(format!("format-{name}"))
                .role("button")
                .label(*name)
                .center_y()
                .child(icon(glyph, COMPOSER_STRIP_ICON).color(t.text_secondary));
            if *name == "paragraph" {
                b = b.child(
                    icon(&icons::CHEVRON_DOWN, COMPOSER_STRIP_CHEVRON).color(t.text_secondary),
                );
            }
            clickable(b, t.hover_pane, DISABLED)
        }));
    }
    r
}

/// The 1 px divider between button groups, in the strip and the bottom row.
fn separator(t: &Theme) -> El {
    el().w(1.0).h(COMPOSER_STRIP_SEPARATOR_H).fill(t.divider)
}

/// A square bottom-row button around `content`, disabled (no action yet).
fn disabled_button(key: &str, content: El, t: &Theme) -> El {
    clickable(
        row()
            .key(key.to_string())
            .role("button")
            .size(COMPOSER_BUTTON, COMPOSER_BUTTON)
            .radius(COMPOSER_BUTTON_RADIUS)
            .center()
            .child(content),
        t.hover_pane,
        DISABLED,
    )
}

/// The "+" button: the one tile with a fill (slack-ui.md "Thread reply composer", bottom row).
fn plus_button(content: El, t: &Theme) -> El {
    clickable(
        row()
            .key("composer-plus")
            .role("button")
            .label("Attach")
            .size(COMPOSER_PLUS_W, COMPOSER_PLUS_H)
            .radius(COMPOSER_PLUS_RADIUS)
            .fill(t.tile_bg)
            .center()
            .child(content),
        t.hover_pane,
        DISABLED,
    )
}

fn bottom_row(t: &Theme, can_send: bool) -> El {
    let glyph = |i: &'static Icon| icon(i, COMPOSER_GLYPH * 1.4).color(t.text_secondary);
    // The send button: filled and live with text to send, a bare dim glyph without.
    let tile = row()
        .key("composer-send")
        .role("button")
        .size(COMPOSER_BUTTON, COMPOSER_BUTTON)
        .radius(COMPOSER_BUTTON_RADIUS)
        .center();
    let tile = if can_send {
        tile.fill(t.send_bg)
            .child(icon(&icons::SEND, COMPOSER_GLYPH).color(t.send_text))
    } else {
        tile.child(icon(&icons::SEND, COMPOSER_GLYPH).color(t.send_disabled))
    };
    let send = clickable_tx(
        tile,
        t.hover_send,
        can_send.then_some(|s: &mut State, tx: &mut Tx| s.submit_composer(tx)),
    );
    row()
        .w_full()
        .h(COMPOSER_BOTTOM_H)
        .px(COMPOSER_INSET)
        .gap(COMPOSER_BUTTON_GAP)
        .center_y()
        .child(plus_button(glyph(&icons::PLUS), t))
        .child(disabled_button(
            "composer-aa",
            rich("Aa", vec![Span::new(0, 2).underline(t.text_secondary)])
                .font(TextStyle::new(SIDEBAR_FONT, 600.0))
                .color(t.text_secondary),
            t,
        ))
        // The emoji picker arrives with A5.
        .child(disabled_button("composer-emoji", glyph(&icons::EMOJI), t))
        .child(disabled_button(
            "composer-mention",
            glyph(&icons::MENTION),
            t,
        ))
        .child(separator(t))
        .child(disabled_button("composer-video", glyph(&icons::VIDEO), t))
        .child(disabled_button("composer-mic", glyph(&icons::MIC), t))
        .child(separator(t))
        .child(disabled_button("composer-slash", glyph(&icons::SLASH), t))
        .child(spacer())
        .child(send)
        .child(disabled_button(
            "composer-send-options",
            icon(&icons::CHEVRON_DOWN, z(8.0)).color(t.send_disabled),
            t,
        ))
}
