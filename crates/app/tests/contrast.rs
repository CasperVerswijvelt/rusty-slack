//! Increase Contrast (phase 10 D8): borders reach 3:1, secondary and tertiary text 4.5:1, and the
//! normal theme is left as it was.

use rune::Color;
use rusty_slack::ui::theme::Theme;
use slack_core::{ThemeId, palette};

fn theme(dark: bool, contrast: bool) -> Theme {
    Theme::themed(dark, contrast, &palette(ThemeId::Aubergine, None))
}

/// `over` composited on the opaque `under` (both linear light), as an opaque colour.
fn over(top: Color, under: Color) -> [f32; 3] {
    let m = |t: f32, u: f32| t * top.a + u * (1.0 - top.a);
    [m(top.r, under.r), m(top.g, under.g), m(top.b, under.b)]
}

fn luminance(c: [f32; 3]) -> f32 {
    0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]
}

/// WCAG contrast ratio of `fg` (translucency composited over `bg`) against `bg`.
fn ratio(fg: Color, bg: Color) -> f32 {
    let (a, b) = (luminance(over(fg, bg)), luminance([bg.r, bg.g, bg.b]));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

#[test]
fn increased_contrast_meets_ratios() {
    for dark in [false, true] {
        let t = theme(dark, true);
        let fills = [t.pane_bg, t.pane_bg_raised, t.popup_bg, t.composer_fill];
        let borders = [
            ("divider", t.divider),
            ("composer_border", t.composer_border),
            ("border_strong", t.border_strong),
            ("popup_ring", t.popup_ring),
            ("checkbox_border", t.checkbox_border),
            ("reaction_hover_ring", t.reaction_hover_ring),
        ];
        for (name, b) in borders {
            for bg in fills {
                let r = ratio(b, bg);
                assert!(r >= 3.0, "{name} dark={dark}: {r:.2} < 3");
            }
        }
        assert_ne!(
            t.text_secondary, t.text_body,
            "secondary equals body dark={dark}"
        );
        assert_ne!(
            t.text_tertiary, t.text_secondary,
            "tertiary equals secondary dark={dark}"
        );
        let texts = [
            ("text_secondary", t.text_secondary),
            ("text_tertiary", t.text_tertiary),
            ("toolbar_glyph", t.toolbar_glyph),
            ("content_pry_70", t.content_pry_70),
        ];
        for (name, fg) in texts {
            for bg in [t.pane_bg, t.pane_bg_raised, t.popup_bg, t.reaction_fill] {
                let r = ratio(fg, bg);
                assert!(r >= 4.5, "{name} dark={dark}: {r:.2} < 4.5");
            }
        }
    }
}

#[test]
fn normal_theme_is_unchanged_by_contrast_pass() {
    for dark in [false, true] {
        let (a, b) = (theme(dark, false), Theme::new(dark));
        assert_eq!(a.divider, b.divider);
        assert_eq!(a.text_secondary, b.text_secondary);
        assert_eq!(a.text_tertiary, b.text_tertiary);
        assert_eq!(a.border_strong, b.border_strong);
        assert_ne!(theme(dark, true).divider, b.divider);
    }
}
