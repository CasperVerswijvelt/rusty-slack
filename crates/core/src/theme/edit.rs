//! What the Appearance pane does with a theme choice: what an edit changes and what it shows.

use super::{CustomTheme, effective_theme};
use crate::settings::{Rgb, Settings, ThemeChoice, ThemeId};

/// One of the four colours of a custom theme.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThemeSlot {
    Navigation,
    Selected,
    Presence,
    Badge,
}

impl ThemeSlot {
    /// In the order of a theme string.
    pub const ALL: [ThemeSlot; 4] = [
        ThemeSlot::Navigation,
        ThemeSlot::Selected,
        ThemeSlot::Presence,
        ThemeSlot::Badge,
    ];

    pub fn name(self) -> &'static str {
        match self {
            ThemeSlot::Navigation => "Navigation",
            ThemeSlot::Selected => "Selected item",
            ThemeSlot::Presence => "Presence",
            ThemeSlot::Badge => "Badge",
        }
    }
}

/// What the text of a colour field is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HexInput {
    Color(Rgb),
    /// Nothing typed: no error, nothing to apply.
    Empty,
    /// Not (yet) a colour: the field says so and nothing changes.
    Bad,
}

pub fn hex_input(text: &str) -> HexInput {
    match Rgb::from_hex(text) {
        Some(c) => HexInput::Color(c),
        None if text.trim().is_empty() => HexInput::Empty,
        None => HexInput::Bad,
    }
}

/// Apply in the import field does something.
pub fn can_import(text: &str) -> bool {
    !text.trim().is_empty()
}

impl ThemeChoice {
    /// The four colours on screen as a custom theme: where an edit starts.
    pub fn shown(&self) -> CustomTheme {
        match (
            effective_theme(self.theme, self.custom.as_ref()),
            self.custom,
        ) {
            (ThemeId::Custom, Some(c)) => c,
            (id, _) => CustomTheme::from_preset(id),
        }
    }

    pub fn color(&self, slot: ThemeSlot) -> Rgb {
        self.shown().colors()[slot as usize]
    }

    /// This choice after picking `c` for `slot`: a custom theme from the colours shown.
    pub fn with_color(mut self, slot: ThemeSlot, c: Rgb) -> Self {
        let in_use = self.sidebar_filled().is_some();
        let mut custom = self.shown();
        match slot {
            ThemeSlot::Navigation => custom.navigation = c,
            ThemeSlot::Selected => custom.selected = Some(c),
            ThemeSlot::Presence => custom.presence = Some(c),
            ThemeSlot::Badge => custom.badge = Some(c),
        }
        self.theme = ThemeId::Custom;
        if in_use {
            self.custom = Some(custom);
        } else {
            // From a preset: the saved custom theme it replaces is kept.
            self.replace_custom(custom);
        }
        self
    }

    /// The sidebar switch belongs to a custom theme: whether it is on, `None` for a preset.
    pub fn sidebar_filled(&self) -> Option<bool> {
        (effective_theme(self.theme, self.custom.as_ref()) == ThemeId::Custom)
            .then(|| self.shown().sidebar_filled)
    }

    pub fn toggle_sidebar_filled(&mut self) {
        if self.sidebar_filled().is_some()
            && let Some(c) = &mut self.custom
        {
            c.sidebar_filled = !c.sidebar_filled;
        }
    }

    /// The navigation colour is too light for white text, so the frame is drawn darker. Not so
    /// when it fills the sidebar, where the text turns dark instead.
    pub fn navigation_darkened(&self) -> bool {
        let c = self.shown();
        !c.sidebar_filled && c.navigation.dark_enough_for_white() != c.navigation
    }

    /// The custom theme and the replaced one change places.
    pub fn swap_previous(&mut self) {
        if self.previous.is_some() {
            std::mem::swap(&mut self.custom, &mut self.previous);
            self.theme = ThemeId::Custom;
        }
    }
}

impl Settings {
    /// The "one theme for all workspaces" switch shows: there is something to choose, or it is
    /// off and has to be reachable.
    pub fn offers_theme_per_workspace(&self, workspaces: usize) -> bool {
        workspaces > 1 || self.theme_per_workspace
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::palette;

    const PICK: Rgb = Rgb(0x12, 0x34, 0x56);

    fn preset(theme: ThemeId) -> ThemeChoice {
        ThemeChoice {
            theme,
            ..ThemeChoice::default()
        }
    }

    #[test]
    fn an_edit_from_a_preset_keeps_the_custom_theme_it_replaces() {
        let saved = CustomTheme::from_sidebar_color(PICK);
        let jade = ThemeChoice {
            custom: Some(saved),
            ..preset(ThemeId::Jade)
        };
        let edited = jade.with_color(ThemeSlot::Badge, PICK);
        assert_eq!(edited.previous, Some(saved));
        // Once Custom is in use, edits leave it alone.
        let again = edited.with_color(ThemeSlot::Presence, PICK);
        assert_eq!(again.previous, Some(saved));
        let custom = ThemeChoice {
            theme: ThemeId::Custom,
            custom: Some(saved),
            previous: None,
        };
        assert_eq!(custom.with_color(ThemeSlot::Badge, PICK).previous, None);
    }

    #[test]
    fn a_preset_shows_its_colours_and_an_edit_starts_from_them() {
        let jade = preset(ThemeId::Jade);
        let frame = palette(ThemeId::Jade, None).frame;
        assert_eq!(jade.color(ThemeSlot::Navigation).rgba(255), frame);
        let shown = jade.shown().colors();
        for slot in ThemeSlot::ALL {
            let edited = jade.with_color(slot, PICK);
            assert_eq!(edited.theme, ThemeId::Custom);
            for other in ThemeSlot::ALL {
                let want = if other == slot {
                    PICK
                } else {
                    shown[other as usize]
                };
                assert_eq!(edited.color(other), want, "{slot:?} {other:?}");
            }
            assert_eq!(edited.previous, None, "an edit keeps no previous");
        }
    }

    #[test]
    fn a_preset_over_a_saved_custom_theme_shows_the_preset() {
        let mut c = preset(ThemeId::Jade);
        c.custom = Some(CustomTheme::from_sidebar_color(PICK));
        assert_eq!(c.shown(), CustomTheme::from_preset(ThemeId::Jade));
        assert_eq!(c.sidebar_filled(), None);
        c.toggle_sidebar_filled();
        assert_eq!(c.custom, Some(CustomTheme::from_sidebar_color(PICK)));
        c.theme = ThemeId::Custom;
        assert_eq!(c.sidebar_filled(), Some(true));
        c.toggle_sidebar_filled();
        assert_eq!(c.sidebar_filled(), Some(false));
        // Custom with nothing saved is Aubergine.
        let empty = preset(ThemeId::Custom);
        assert_eq!(empty.shown(), CustomTheme::from_preset(ThemeId::Aubergine));
        assert_eq!(empty.sidebar_filled(), None);
    }

    #[test]
    fn a_light_navigation_colour_is_noted_on_the_frame_only() {
        let light =
            preset(ThemeId::Aubergine).with_color(ThemeSlot::Navigation, Rgb(0xf2, 0xc7, 0x44));
        assert!(light.navigation_darkened());
        let mut filled = light;
        filled.toggle_sidebar_filled();
        assert!(!filled.navigation_darkened());
        assert!(!preset(ThemeId::Banana).navigation_darkened());
    }

    #[test]
    fn previous_and_custom_change_places() {
        let a = CustomTheme::from_sidebar_color(PICK);
        let b = CustomTheme::from_preset(ThemeId::Jade);
        let mut c = ThemeChoice {
            theme: ThemeId::Lagoon,
            custom: Some(a),
            previous: Some(b),
        };
        c.swap_previous();
        assert_eq!(
            (c.theme, c.custom, c.previous),
            (ThemeId::Custom, Some(b), Some(a))
        );
        c.swap_previous();
        assert_eq!((c.custom, c.previous), (Some(a), Some(b)));
        let mut none = preset(ThemeId::Jade);
        none.swap_previous();
        assert_eq!(none, preset(ThemeId::Jade));
    }

    #[test]
    fn field_text_is_a_colour_nothing_or_bad() {
        assert_eq!(hex_input(" #123456 "), HexInput::Color(PICK));
        assert_eq!(hex_input("123456"), HexInput::Color(PICK));
        assert_eq!(hex_input("  "), HexInput::Empty);
        // Half typed: no short form that would jump to another colour.
        for half in ["#", "#123", "#12345", "#1234567", "zz"] {
            assert_eq!(hex_input(half), HexInput::Bad, "{half}");
        }
        assert!(!can_import("  "));
        assert!(can_import("#1"));
    }

    #[test]
    fn the_workspace_switch_shows_with_two_or_while_off() {
        let mut s = Settings::default();
        assert!(!s.offers_theme_per_workspace(1));
        assert!(s.offers_theme_per_workspace(2));
        s.theme_per_workspace = true;
        assert!(s.offers_theme_per_workspace(1));
    }
}
