//! The up and down buttons of a row in a list the user puts in order (Preferences > Navigation,
//! "Edit tabs"), and what is said of a press. Their keys are `<list>-up-<id>` and
//! `<list>-down-<id>`.

use super::{State, clickable::clickable, icons, theme::*};
use rune::{El, Icon, LiveRegion, Tx, icon, row};
use slack_core::place_said;

const BUTTON: f32 = 28.0;

fn key(list: &str, up: bool, id: &str) -> String {
    let way = if up { "up" } else { "down" };
    format!("{list}-{way}-{id}")
}

/// Both buttons of the row of `id`, named `name`. `to` is where each goes, `None` at the end of
/// its way; `press` moves the row there, told whether it went up.
pub(super) fn step_buttons<P: Copy + 'static>(
    list: &str,
    id: &str,
    name: &str,
    to: [Option<P>; 2],
    t: &Theme,
    press: impl Fn(&mut State, P, bool, &mut Tx) + Copy + 'static,
) -> [El; 2] {
    let step = |up: bool, glyph: &'static Icon, to: Option<P>| {
        let way = if up { "up" } else { "down" };
        let words = format!("Move {name} {way}");
        let button = row()
            .key(key(list, up, id))
            .role("button")
            .label(words.clone())
            .help(words)
            .size(BUTTON, BUTTON)
            .radius(TOOLBAR_BUTTON_RADIUS)
            .center()
            .child(icon(glyph, 16.0).color(t.toolbar_glyph))
            .press_on_return();
        let press = to.map(|to| move |s: &mut State, tx: &mut Tx| press(s, to, up, tx));
        clickable(button, t.hover_pane, press)
    };
    [
        step(true, &icons::CHEVRON_UP_16, to[0]),
        step(false, &icons::CHEVRON_DOWN_16, to[1]),
    ]
}

/// Says where a button put the row of `id`: now at `at` (from 0) of `of`. `ended`: it can go no
/// further that way, so the pressed button is disabled; returns the key of the other one, to take
/// the focus of a keyboard.
pub(super) fn stepped(
    list: &str,
    id: &str,
    name: &str,
    (at, of): (usize, usize),
    up: bool,
    ended: bool,
    tx: &mut Tx,
) -> Option<String> {
    tx.announce(place_said(name, at, of), LiveRegion::Polite);
    (ended && tx.by_keys()).then(|| key(list, !up, id))
}
