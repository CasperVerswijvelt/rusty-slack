//! Reaction pills under a message body (slack-ui.md "Reaction pill"): emoji and count, your own
//! highlighted, click toggles; an add pill at the end of a row that has reactions opens the picker.

use super::{
    Pane, State, clickable::clickable, emoji_picker::Target, icons, motion::Motion,
    reaction_tip::Hovered, theme::*,
};
use rune::{Color, El, Pixels, SurfaceFit, TextStyle, Transition, Tx, el, icon, row, text};
use slack_core::{Command, EmojiRef, MessageRow, ReactionRow};
use std::time::Duration;

/// Key of the add-reaction pill of message `ts`.
pub(super) fn add_key(pane: Pane, ts: &str) -> String {
    format!("{}add-reaction-{ts}", pane.prefix())
}

/// One emoji as text: the unicode character at `size`, or `:name:` for a custom emoji. Pills
/// and message text draw a custom emoji's image through `custom` and fall back to this.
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

/// Where a custom emoji's image is: `None` for an unknown one, and for one that failed and has
/// not loaded since (also while its retry runs): the caller draws `:name:`. `Some(None)` while it
/// loads, `Some(Some(pixels))` once decoded, decoded for a draw `size` points square.
pub(super) fn custom_pixels(s: &State, e: &EmojiRef, size: f32) -> Option<Option<Pixels>> {
    let key = e.custom.as_ref()?;
    if s.image_failed(key) {
        return None;
    }
    // A custom emoji does not play under the pointer.
    let img = if s.animations_play.get() {
        s.image_sized(key, size)
    } else {
        s.still_sized(key, size)
    };
    if img.is_none() && s.image_has_failed(key) {
        return None;
    }
    Some(img.map(|i| i.pixels().clone()))
}

/// A custom emoji in a pill at `size` square: its image once decoded, an empty box of the same
/// size until then (landing moves nothing). `None` as `custom_pixels`. `scope` and `at` (the
/// pill's index) keep the element keys unique.
pub(super) fn custom(s: &State, e: &EmojiRef, size: f32, scope: &str, at: usize) -> Option<El> {
    let px = custom_pixels(s, e, size)?;
    let b = el()
        .size(size, size)
        .role("img")
        .label(format!(":{}:", e.name));
    Some(match px {
        Some(px) => b
            .key(format!("emoji-image-{scope}-{}-{at}", e.name))
            .pixels_fit(&px, SurfaceFit::Fit),
        None => b
            .key(format!("emoji-box-{scope}-{}-{at}", e.name))
            .transition(Transition::none()),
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
    for (i, rr) in m.reactions.iter().enumerate() {
        r = r.child(
            pill(s, m, rr, t, pane, i)
                .transition(Transition::opacity())
                .transition_opacity_motion(fade, fade),
        );
    }
    Some(r.child(add_pill(s, m, t, pane)))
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

fn pill(s: &State, m: &MessageRow, rr: &ReactionRow, t: &Theme, pane: Pane, at: usize) -> El {
    let (count_color, weight) = if rr.mine {
        (t.reaction_own_text, 700.0)
    } else {
        (t.text_strong, 400.0)
    };
    let mut body = pill_base(t)
        .role("button")
        .label(rr.a11y_label())
        .append_control_description(rr.who_said())
        .checked(rr.mine)
        .gap(REACTION_GAP)
        .shrink()
        .min_w(0.0)
        .child(
            (!s.settings.emoji_as_text)
                .then(|| {
                    let scope = format!("reaction-{}", m.ts);
                    custom(s, &rr.emoji, EMOJI_PILL_IMAGE, &scope, at)
                })
                .flatten()
                .unwrap_or_else(|| emoji(&rr.emoji, REACTION_EMOJI, count_color).truncate()),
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
    let hovered = Hovered {
        pane,
        ts: m.ts.clone(),
        name: rr.emoji.name.clone(),
    };
    let focused = hovered.clone();
    body = body
        .key(hovered.key())
        // By the keys, as the pointer resting on it; a press must not bring it back.
        .on_focus_change(move |s: &mut State, on: bool, tx: &mut Tx| {
            s.focus_reaction(&focused, on && tx.focus_visible(), tx)
        })
        .hover_delays(Motion::TOOLTIP_DELAY, Duration::ZERO)
        .on_hover_change(move |s: &mut State, inside: bool, _: &mut Tx| {
            s.hover_reaction(&hovered, inside)
        });
    let (ts, name) = (m.ts.clone(), rr.emoji.name.clone());
    clickable(
        body,
        Color::TRANSPARENT,
        s.messages_change(pane).then_some(move |s: &mut State| {
            // A press hides a tooltip.
            s.reaction_tip = None;
            s.reaction_due = None;
            s.toggle_reaction(pane, &ts, &name)
        }),
    )
}

fn add_pill(s: &State, m: &MessageRow, t: &Theme, pane: Pane) -> El {
    let key = add_key(pane, &m.ts);
    let ts = m.ts.clone();
    let anchor = key.clone();
    clickable(
        pill_base(t)
            .key(key)
            .role("button")
            .label("Add reaction")
            .help("Add reaction")
            .w(REACTION_ADD_W)
            .px(0.0)
            .center()
            .child(icon(&icons::EMOJI_ADD_20, REACTION_ADD_GLYPH).color(t.reaction_add_glyph)),
        Color::TRANSPARENT,
        (s.messages_change(pane)).then_some(move |s: &mut State, tx: &mut rune::Tx| {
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
    pub(super) fn toggle_reaction(&mut self, pane: Pane, ts: &str, name: &str) {
        let channel = self.pane_channel(pane).map(str::to_string);
        if let Some(channel) = channel.filter(|_| self.messages_change(pane)) {
            self.command(Command::ToggleReaction {
                channel,
                ts: ts.to_string(),
                name: name.to_string(),
            });
        }
    }
}
