//! The emoji choices of Preferences > Messages: large emoji, the one-click reactions and the
//! default skin tone. All kept on this computer.

use super::{
    notifications::section,
    rows::{radio_group, radio_row, switch_row},
};
use crate::ui::{State, clickable::clickable, emoji_picker, theme::*};
use rune::{El, Tx, row};
use slack_core::{OneClick, skin_tone_choices};

/// Tones 1 to 6, as a reader of the screen hears them.
const TONES: [&str; 6] = [
    "No skin tone",
    "Light skin tone",
    "Medium-light skin tone",
    "Medium skin tone",
    "Medium-dark skin tone",
    "Dark skin tone",
];
const BUTTON: f32 = 36.0;
const GLYPH: f32 = 20.0;

impl State {
    /// An emoji picked for place `at` of your own three one-click reactions.
    pub(in crate::ui) fn set_quick_slot(&mut self, at: usize, name: &str) {
        self.set_choices(|set| set.one_click = set.one_click.with_slot(at, name));
    }
}

/// A square button of a row of emoji; `on` rings it.
fn square(key: String, label: String, on: bool, t: &Theme) -> El {
    let ring = if on { t.accent_blue } else { t.border_strong };
    row()
        .key(key)
        .label(label.clone())
        .help(label)
        .size(BUTTON, BUTTON)
        .radius(6.0)
        .border(if on { 2.0 } else { 1.0 }, ring)
        .center()
}

pub(super) fn sections(s: &State, t: &Theme) -> [El; 2] {
    let large = s.settings.large_emoji;
    let as_text = s.settings.emoji_as_text;
    let set = &s.settings.one_click;
    let shown = *set != OneClick::Off;
    let own = matches!(set, OneClick::Own(_));
    let mut emoji = section("Emoji", t)
        .child(switch_row(
            "prefs-emoji-as-text",
            "Display emoji as Unicode or plain text",
            as_text,
            Some(move |s: &mut State, tx: &mut Tx| {
                s.change_row_heights(move |set| set.emoji_as_text = !as_text, tx)
            }),
            None,
            t,
        ))
        .child(switch_row(
            "prefs-large-emoji",
            "Make emoji larger in messages without text",
            large,
            (!as_text).then_some(move |s: &mut State, tx: &mut Tx| {
                s.change_row_heights(move |set| set.large_emoji = !large, tx)
            }),
            as_text.then_some("Emoji show as text, so none is larger."),
            t,
        ))
        .child(switch_row(
            "prefs-one-click",
            "Show one-click reactions on messages",
            shown,
            Some(move |s: &mut State| {
                let next = if shown {
                    OneClick::Off
                } else {
                    OneClick::MostUsed
                };
                s.set_choices(|set| set.one_click = next);
            }),
            None,
            t,
        ));
    if shown {
        let choices = [
            radio_row(
                "prefs-one-click-used",
                "Most used",
                !own,
                |s: &mut State| s.set_choices(|set| set.one_click = OneClick::MostUsed),
                t,
            ),
            radio_row(
                "prefs-one-click-own",
                "Choose three emoji",
                own,
                move |s: &mut State| {
                    if !own {
                        let start = OneClick::own_from(&s.view_state().quick_reactions);
                        s.set_choices(|set| set.one_click = start);
                    }
                },
                t,
            ),
        ];
        emoji = emoji.child(radio_group("One-click reactions", choices));
    }
    if own {
        let slots = s.view_state().quick_reactions.iter().enumerate();
        let slots = slots.map(|(at, e)| {
            let key = format!("prefs-one-click-{at}");
            let label = format!("Change one-click reaction {}: {}", at + 1, e.name);
            let face = emoji_picker::glyph(s, e, GLYPH, "slot", t);
            let button = square(key.clone(), label, false, t).role("button");
            clickable(
                button.child(face),
                t.hover_pane,
                Some(move |s: &mut State, tx: &mut Tx| {
                    let target = emoji_picker::Target::QuickSlot(at);
                    s.open_picker(target, key.clone(), tx)
                }),
            )
        });
        emoji = emoji.child(row().px(8.0).gap(8.0).children(slots));
    }
    // What new emoji take now: the choice made here, else the account's.
    let now = s.view_state().skin_tone.unwrap_or(1);
    let tones = skin_tone_choices();
    let tones = tones
        .iter()
        .zip(TONES)
        .zip(1u8..)
        .map(|((e, label), tone)| {
            let key = format!("prefs-skin-tone-{tone}");
            let button = square(key, label.to_string(), tone == now, t)
                .role("radio")
                .checked(tone == now)
                .child(emoji_picker::glyph(s, e, GLYPH, "tone", t));
            clickable(
                button,
                t.hover_pane,
                Some(move |s: &mut State| s.set_choices(|set| set.skin_tone = Some(tone))),
            )
        });
    let tone = section("Default skin tone", t).child(
        row()
            .role("radiogroup")
            .label("Default skin tone")
            .px(8.0)
            .gap(8.0)
            .children(tones),
    );
    [emoji, tone]
}
