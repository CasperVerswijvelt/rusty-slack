//! Reaction pills under a message body (slack-ui.md "Reaction pill"): emoji and count, your own
//! highlighted, click toggles; an add pill at the end of a row that has reactions opens the picker.

use super::{
    Pane, State, clickable::clickable, emoji_picker::Target, icons, motion::Motion, theme::*,
};
use rune::{Color, El, SurfaceFit, TextStyle, Transition, el, icon, row, text};
use slack_core::{Command, EmojiRef, MessageRow, ReactionRow};
use std::time::Duration;

/// Key of the add-reaction pill of message `ts`.
pub(super) fn add_key(pane: Pane, ts: &str) -> String {
    format!("{}add-reaction-{ts}", pane.prefix())
}

/// One emoji at `size`. A custom emoji (no unicode) is its `:name:` as text until the
/// picker's cell; pills and message text draw its image through `custom`.
pub(super) fn emoji(e: &EmojiRef, size: f32, color: Color) -> El {
    match &e.unicode {
        Some(u) => text(u.clone())
            .font(TextStyle::new(size, 400.0))
            .color(color),
        None => text(format!(":{}:", e.name))
            .font(TextStyle::new(REACTION_COUNT_FONT, 400.0))
            .color(color),
    }
}

/// A custom emoji at `size` square: its image once decoded, an empty box of the same size until
/// then (landing moves nothing). `None` for an unknown or failed one: the caller draws `:name:`.
/// `scope` keeps the element keys unique.
pub(super) fn custom(s: &State, e: &EmojiRef, size: f32, scope: &str) -> Option<El> {
    let key = e.custom.as_ref()?;
    if s.image_failed(key) {
        return None;
    }
    let b = el().size(size, size);
    Some(match s.image(key) {
        Some(img) => b
            .key(format!("emoji-image-{scope}-{}", e.name))
            .pixels_fit(img.pixels(), SurfaceFit::Fit),
        None => b.key(format!("emoji-box-{scope}-{}", e.name)),
    })
}

/// The pill row of `m`, `None` without reactions.
pub(super) fn bar(s: &State, m: &MessageRow, t: &Theme, pane: Pane) -> Option<El> {
    if m.reactions.is_empty() {
        return None;
    }
    // Pills appear and go with a fade (motion.md: things that appear fade).
    let fade = Motion::fade(Motion::SHORT, Duration::ZERO);
    let mut r = row()
        .w_full()
        .flex_wrap()
        .gap(REACTION_BAR_GAP)
        .mt(REACTION_BAR_TOP);
    for rr in &m.reactions {
        r = r.child(
            pill(s, m, rr, t, pane)
                .transition(Transition::opacity())
                .transition_opacity_motion(fade, fade),
        );
    }
    Some(r.child(add_pill(m, t, pane)))
}

fn pill_base(t: &Theme) -> El {
    row()
        .h(REACTION_H)
        .px(REACTION_PAD_X)
        .radius(REACTION_H / 2.0)
        .fill(t.reaction_fill)
        .border(REACTION_RING, Color::TRANSPARENT)
        .hover_border(t.reaction_hover_ring)
        .center_y()
}

fn pill(s: &State, m: &MessageRow, rr: &ReactionRow, t: &Theme, pane: Pane) -> El {
    let (count_color, weight) = if rr.mine {
        (t.reaction_own_text, 700.0)
    } else {
        (t.text_strong, 400.0)
    };
    let mut body = pill_base(t)
        .key(format!(
            "{}reaction-{}-{}",
            pane.prefix(),
            m.ts,
            rr.emoji.name
        ))
        .role("button")
        .label(format!(
            "{} {}, {}",
            rr.emoji.name,
            rr.count,
            if rr.mine { "you reacted" } else { "react" }
        ))
        .gap(REACTION_GAP)
        .child(
            custom(
                s,
                &rr.emoji,
                EMOJI_PILL_IMAGE,
                &format!("reaction-{}", m.ts),
            )
            .unwrap_or_else(|| emoji(&rr.emoji, REACTION_EMOJI, count_color)),
        )
        .child(
            text(rr.count.to_string())
                .font(TextStyle::new(REACTION_COUNT_FONT, weight).lh(REACTION_COUNT_FONT))
                .color(count_color),
        );
    if rr.mine {
        body = body
            .fill(t.reaction_own_fill)
            .border(REACTION_RING, t.reaction_own_ring)
            .hover_border(t.reaction_own_ring);
    }
    let (ts, name) = (m.ts.clone(), rr.emoji.name.clone());
    clickable(
        body,
        Color::TRANSPARENT,
        Some(move |s: &mut State| s.toggle_reaction(&ts, &name)),
    )
}

fn add_pill(m: &MessageRow, t: &Theme, pane: Pane) -> El {
    let key = add_key(pane, &m.ts);
    let ts = m.ts.clone();
    let anchor = key.clone();
    clickable(
        pill_base(t)
            .key(key)
            .role("button")
            .label("Add reaction")
            .w(REACTION_ADD_W)
            .px(0.0)
            .center()
            .child(icon(&icons::EMOJI_ADD, REACTION_ADD_GLYPH).color(t.reaction_add_glyph)),
        Color::TRANSPARENT,
        Some(move |s: &mut State, tx: &mut rune::Tx| {
            s.open_picker(
                Target::Message {
                    pane,
                    ts: ts.clone(),
                },
                anchor.clone(),
                tx,
            )
        }),
    )
}

impl State {
    /// Adds your reaction `name` to message `ts`, or takes it back when it is yours (`Core` decides).
    pub(super) fn toggle_reaction(&mut self, ts: &str, name: &str) {
        if let Some(channel) = self.view.selected.clone() {
            self.command(Command::ToggleReaction {
                channel,
                ts: ts.to_string(),
                name: name.to_string(),
            });
        }
    }
}
