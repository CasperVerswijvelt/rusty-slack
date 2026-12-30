//! The custom theme: four colours and where the first one goes.

use serde::{Deserialize, Serialize};

use super::{
    BLACK, MIN_CONTRAST, Palette, SHAPE_CONTRAST, SharedTheme, WHITE, closest_lightness,
    from_frame, from_sidebar,
    grounds::{PURE_BLACK, fit_sidebar, over},
    opaque, palette,
};
use crate::settings::{Rgb, ThemeId};

/// What the app draws for a colour nobody picked, in light: its green presence dot and its red
/// count pill. The app's tokens read them.
pub const APP_PRESENCE: Rgb = Rgb(0x00, 0x7a, 0x5a);
/// The green dot in dark.
pub const APP_PRESENCE_DARK: Rgb = Rgb(0x17, 0x7e, 0x56);
pub const APP_BADGE: Rgb = Rgb(0xe0, 0x1e, 0x5a);
/// The letter tile on a selected row when a picked colour carries white text.
const DARK_TILE: u32 = 0x00000040;

/// Four colours. `None` is drawn as without a custom theme; a picked colour is drawn exactly,
/// except a presence dot that would not show.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct CustomTheme {
    pub navigation: Rgb,
    pub selected: Option<Rgb>,
    pub presence: Option<Rgb>,
    pub badge: Option<Rgb>,
    /// The navigation colour is the sidebar itself, else the frame around a light tinted one.
    pub sidebar_filled: bool,
}

impl CustomTheme {
    /// The old single sidebar colour.
    pub fn from_sidebar_color(c: Rgb) -> Self {
        CustomTheme {
            navigation: c,
            selected: None,
            presence: None,
            badge: None,
            sidebar_filled: true,
        }
    }

    /// Where editing a preset starts.
    pub fn from_preset(id: ThemeId) -> Self {
        CustomTheme {
            sidebar_filled: false,
            ..Self::from_sidebar_color(opaque(palette(id, None).frame))
        }
    }

    /// Navigation, selected, presence, badge, as shown in light.
    pub fn colors(&self) -> [Rgb; 4] {
        [
            self.navigation,
            self.selected
                .unwrap_or_else(|| opaque(derive(self).selected_bg)),
            self.presence.unwrap_or(APP_PRESENCE),
            self.badge.unwrap_or(APP_BADGE),
        ]
    }

    /// The theme of a shared string. The old forms coloured the sidebar itself; four colours
    /// say nothing about it, so it stays as in `current`, the custom theme in use.
    pub fn from_shared(s: &SharedTheme, current: Option<&CustomTheme>) -> Self {
        let [navigation, selected, presence, badge] = s.colors;
        CustomTheme {
            navigation,
            selected: Some(selected),
            presence: Some(presence),
            badge: Some(badge),
            sidebar_filled: s.old_form || current.is_some_and(|c| c.sidebar_filled),
        }
    }
}

/// Near black or white, whichever reads better on `bg`; pure black or white if that is not
/// enough.
fn text_on(bg: Rgb) -> Rgb {
    let better = |a: Rgb, b: Rgb| {
        if a.contrast(bg) >= b.contrast(bg) {
            a
        } else {
            b
        }
    };
    let text = better(BLACK, WHITE);
    if text.contrast(bg) >= MIN_CONTRAST {
        text
    } else {
        better(PURE_BLACK, WHITE)
    }
}

pub(super) fn derive(c: &CustomTheme) -> Palette {
    let mut p = if c.sidebar_filled {
        from_sidebar(c.navigation)
    } else {
        from_frame(c.navigation)
    };
    if let Some(selected) = c.selected {
        let text = text_on(selected);
        p.selected_bg = selected.rgba(255);
        p.selected_bg_dark = p.selected_bg;
        p.selected_text = text.rgba(255);
        if text == WHITE {
            p.selected_tile = DARK_TILE;
        }
    }
    if let Some(badge) = c.badge {
        p.count_bg = Some(badge.rgba(255));
        p.count_text = Some(text_on(badge).rgba(255));
    }
    finish(p, c.presence)
}

/// `p` fitted to the grounds it draws, with the presence dots of `picked` (else the app's
/// green). A dot that would not show on its ground, hovered too, is drawn lighter or darker, the
/// app's green too.
pub(super) fn finish(p: Palette, picked: Option<Rgb>) -> Palette {
    let mut p = fit_sidebar(p);
    let on = |default: Rgb, bg: u32, hover: u32| {
        let grounds = [opaque(bg), over(hover, opaque(bg))];
        let shows = |dot: Rgb| grounds.iter().all(|&g| dot.contrast(g) >= SHAPE_CONTRAST);
        let dot = closest_lightness(picked.unwrap_or(default), shows);
        (picked.is_some() || dot != default).then(|| dot.rgba(255))
    };
    p.presence = on(APP_PRESENCE, p.sidebar_bg, p.hover);
    p.presence_dark = on(APP_PRESENCE_DARK, p.sidebar_bg_dark, p.hover_dark);
    // The rail's dot is cut out in the frame colour: no hover lies under it.
    p.rail_presence = on(APP_PRESENCE, p.frame, 0);
    p.rail_presence_dark = on(APP_PRESENCE_DARK, p.frame_dark, 0);
    p
}
