//! Who reacted, over the reaction pill the pointer rests on or the keys are on (slack-ui.md "Reaction tooltip"): the
//! emoji large, the names, and "reacted with :tada:". Rune's own tooltips (`tooltip.rs`) hold
//! text only.

use super::{
    Pane, State,
    emoji_picker::glyph,
    motion::Motion,
    reactions::{custom_pixels, emoji},
    switcher::appear_now,
    theme::*,
};
use rune::{Align, El, Side, Span as Run, TextStyle, Tx, col, el, memo, rich};
use rune_kit::{FloatingPlacement, Placement};
use slack_core::{Command, ReactionRow};

const KEY: &str = "reaction-tip";

/// The pill under the pointer or with the keys.
#[derive(Clone, PartialEq)]
pub(super) struct Hovered {
    pub pane: Pane,
    pub ts: String,
    pub name: String,
}

impl Hovered {
    /// The key of its pill.
    pub fn key(&self) -> String {
        format!("{}reaction-{}-{}", self.pane.prefix(), self.ts, self.name)
    }

    fn reaction<'a>(&self, s: &'a State) -> Option<&'a ReactionRow> {
        let rows = s.pane_info(self.pane)?.rows;
        let m = rows.iter().rev().find(|m| m.ts == self.ts)?;
        m.reactions.iter().find(|r| r.emoji.name == self.name)
    }
}

impl State {
    /// The keys came onto a pill or left it: they wait as the resting pointer does, so tabbing
    /// along flashes nothing.
    pub(super) fn focus_reaction(&mut self, pill: &Hovered, on: bool, tx: &mut Tx) {
        if !on {
            self.reaction_due.take_if(|(h, _)| h == pill);
            return self.hover_reaction(pill, false);
        }
        let waiting = self.reaction_due.replace((pill.clone(), tx.clock()));
        if waiting.is_none() {
            await_tip(tx);
        }
    }

    /// The pointer rested on a pill, or left it. Resting asks for the names core lacks.
    pub(super) fn hover_reaction(&mut self, pill: &Hovered, inside: bool) {
        if !inside {
            self.reaction_tip.take_if(|h| h == pill);
            return;
        }
        self.reaction_tip = Some(pill.clone());
        let channel = self.pane_channel(pill.pane).map(str::to_string);
        if let Some(channel) = channel.filter(|_| pill.reaction(self).is_some_and(|r| r.unnamed)) {
            self.command(Command::NameReactors {
                channel,
                ts: pill.ts.clone(),
                name: pill.name.clone(),
            });
        }
    }
}

/// Shows the tip of [`State::reaction_due`] once it has waited `TOOLTIP_DELAY`.
fn await_tip(tx: &mut Tx) {
    tx.after_presented(|s: &mut State, _, tx: &mut Tx| {
        let Some((pill, since)) = s.reaction_due.clone() else {
            return;
        };
        if tx.clock() - since < Motion::TOOLTIP_DELAY.as_secs_f64() {
            return await_tip(tx);
        }
        s.reaction_due = None;
        s.hover_reaction(&pill, true);
    });
}

/// The tooltip and its arrow, while the pointer or the keys are on a pill and no menu or modal
/// is open. It comes after `TOOLTIP_DELAY` for either and fades out, as every tooltip
/// (`docs/motion.md`).
pub(super) fn view(s: &State, t: &Theme) -> Vec<El> {
    let Some((pill, r)) = s
        .reaction_tip
        .as_ref()
        .filter(|_| !s.overlay_open())
        .and_then(|h| Some((h, h.reaction(s)?)))
    else {
        return Vec::new();
    };
    let anchor = pill.key();
    let verb = format!("reacted with :{}:", r.emoji.name);
    let words = format!("{} {verb}", r.who);
    let quiet = Run::new(r.who.len(), words.len())
        .weight(400.0)
        .color(t.reaction_tip_quiet);
    let body = col()
        .key(KEY)
        .role("tooltip")
        .label(words.clone())
        .max_w(if r.count > 9 {
            REACTION_TIP_WIDE_W
        } else {
            REACTION_TIP_W
        })
        .px(REACTION_TIP_PAD_X)
        .py(REACTION_TIP_PAD_Y)
        .radius(REACTION_TIP_RADIUS)
        .fill(t.reaction_tip_bg)
        .shadow(0.0, REACTION_TIP_EDGE, t.reaction_tip_edge)
        // A window too low for all the names cuts them off.
        .clip_soft(0.0)
        .items_center()
        .children(emoji_box(s, r, t))
        .child(
            rich(words, vec![quiet])
                .font(TextStyle::new(REACTION_TIP_FONT, 700.0).lh(REACTION_TIP_LINE))
                .color(t.tooltip_text)
                .align(Align::Center)
                .wrap_anywhere(),
        );
    // Its own element: the tooltip moves aside at the window's edge, the arrow stays on the pill,
    // on the side the tooltip found room.
    let side = match memo::anchor_placement(KEY) {
        Some((Side::Bottom, _)) => Placement::Bottom,
        _ => Placement::Top,
    };
    let arrow = el()
        .key("reaction-tip-arrow")
        .size(REACTION_TIP_ARROW, REACTION_TIP_ARROW)
        .rotate(std::f32::consts::FRAC_PI_4)
        .fill(t.reaction_tip_bg);
    let at = |e: El, side: Placement, gap: f32| {
        appear_now(FloatingPlacement::new(side).gap(gap).apply(e, &anchor))
    };
    vec![
        at(body, Placement::Top, REACTION_TIP_GAP),
        at(arrow, side, REACTION_TIP_GAP - REACTION_TIP_ARROW / 2.0),
    ]
}

/// The emoji in its square; none for a custom emoji without an image (its name is in the text).
/// With emoji as text, a standard one is at text size and a custom one is only its name.
fn emoji_box(s: &State, r: &ReactionRow, t: &Theme) -> Option<El> {
    let e = &r.emoji;
    if s.settings.emoji_as_text {
        let small = |_| emoji(e, REACTION_TIP_FONT, t.tooltip_text);
        return e.unicode.as_ref().map(small);
    }
    let size = match e.unicode {
        Some(_) => REACTION_TIP_EMOJI,
        None => REACTION_TIP_IMAGE,
    };
    let drawn = e.unicode.is_some() || custom_pixels(s, e, size).is_some();
    drawn.then(|| {
        // In the tooltip's text colour: an emoji drawn as plain text must not match the fill.
        let drawing = match e.custom {
            None => emoji(e, size, t.tooltip_text),
            Some(_) => glyph(s, e, size, "tip", t),
        };
        el().size(REACTION_TIP_TILE, REACTION_TIP_TILE)
            .mb(REACTION_TIP_TILE_GAP)
            .center()
            .child(drawing)
    })
}
