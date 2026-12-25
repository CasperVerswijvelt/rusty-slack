//! Increase Contrast (phase 10 D8): borders reach 3:1, secondary and tertiary text 4.5:1, and the
//! normal theme is left as it was.

use rune::Color;
use rusty_slack::ui::theme::{PENDING_OPACITY, Theme};
use slack_core::{PRESETS, ThemeId, palette};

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

/// A colour as the sRGB channels (0 to 1) it is drawn with. Rune blends in sRGB.
fn encoded(c: Color) -> [f32; 3] {
    let e = |v: f32| {
        if v <= 0.0031308 {
            v * 12.92
        } else {
            1.055 * v.powf(1.0 / 2.4) - 0.055
        }
    };
    [e(c.r), e(c.g), e(c.b)]
}

/// The opaque colours of `layers`, drawn one over the other on the opaque `base`.
fn blend(base: Color, layers: &[(Color, f32)]) -> [f32; 3] {
    layers.iter().fold(encoded(base), |under, &(c, opacity)| {
        let (top, a) = (encoded(c), c.a * opacity);
        std::array::from_fn(|i| top[i] * a + under[i] * (1.0 - a))
    })
}

fn contrast_of(a: [f32; 3], b: [f32; 3]) -> f32 {
    let l = |c: [f32; 3]| {
        luminance(c.map(|v| {
            if v <= 0.04045 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        }))
    };
    let (a, b) = (l(a), l(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// A message row's ground: its name, its opaque colour and what is drawn over it.
type Ground = (&'static str, Color, Vec<(Color, f32)>);

/// One line of the table: what, the ratio it has and the lowest it may have.
type Line = (String, f32, f32);

/// Text needs 4.5, shapes and large text 3.
fn table(t: &Theme) -> Vec<Line> {
    let mut out: Vec<Line> = Vec::new();
    let mut add = |name: String, fg: [f32; 3], bg: [f32; 3], min: f32| {
        out.push((name, contrast_of(fg, bg), min));
    };
    // `fg` at `opacity` over the layers on `base`.
    let on = |base: Color, layers: &[(Color, f32)], fg: Color, opacity: f32| {
        let mut all = layers.to_vec();
        all.push((fg, opacity));
        (blend(base, &all), blend(base, layers))
    };
    let rows: [Ground; 4] = [
        ("pane", t.pane_bg, vec![]),
        ("hovered row", t.pane_bg, vec![(t.row_hover, 1.0)]),
        ("saved row", t.saved_row, vec![]),
        ("pinned row", t.pinned_row, vec![]),
    ];
    for (row, base, under) in &rows {
        let with = |top: Color| {
            let mut l = under.clone();
            l.push((top, 1.0));
            l
        };
        for (name, layers, fg) in [
            ("link", under.clone(), t.link),
            ("mention", with(t.mention_tint), t.mention_text),
            ("code", with(t.code_fill), t.code_text),
            ("danger text", under.clone(), t.danger),
        ] {
            let (fg, bg) = on(*base, &layers, fg, 1.0);
            add(format!("{name} on {row}"), fg, bg, 4.5);
        }
        // The jump's tint over the row, and the chip over that.
        if *row != "hovered row" {
            let mut l = with(t.row_editing);
            l.push((t.mention_flash, 1.0));
            let (fg, bg) = on(*base, &l, t.mention_text, 1.0);
            add(format!("mention flashing on {row}"), fg, bg, 4.5);
        }
    }
    let (fg, bg) = on(t.highlight_yellow, &[], t.mention_text, 1.0);
    add("own mention".into(), fg, bg, 4.5);
    for (name, base) in [("raised", t.pane_bg_raised), ("popup", t.popup_bg)] {
        let (fg, bg) = on(base, &[], t.danger, 1.0);
        add(format!("danger text on {name}"), fg, bg, 4.5);
    }
    let (fg, bg) = on(t.pane_bg, &[], t.new_marker, 1.0);
    add("new marker".into(), fg, bg, 4.5);
    for (name, c) in [("body", t.text_body), ("secondary", t.text_secondary)] {
        let (fg, bg) = on(t.pane_bg, &[], c, PENDING_OPACITY);
        add(format!("sending, {name} text"), fg, bg, 4.5);
    }
    for (name, base) in [
        ("pane", t.pane_bg),
        ("raised", t.pane_bg_raised),
        ("popup", t.popup_bg),
        ("composer", t.composer_fill),
    ] {
        let (fg, bg) = on(base, &[], t.composer_border, 1.0);
        add(format!("composer border on {name}"), fg, bg, 3.0);
    }
    for (name, base) in [("pane", t.pane_bg), ("raised", t.pane_bg_raised)] {
        let (fg, bg) = on(base, &[], t.star_on, 1.0);
        add(format!("star on {name}"), fg, bg, 3.0);
    }
    for (name, c) in [("read", t.sidebar_text), ("unread", t.sidebar_text_unread)] {
        let (fg, bg) = on(t.sidebar_bg, &[], c, t.muted_opacity);
        add(format!("muted {name} row"), fg, bg, 4.5);
        assert!(t.muted_opacity < 1.0, "muted rows look like the others");
        // Hovered, a muted row takes the normal colour.
        let (fg, bg) = on(t.sidebar_bg, &[(t.hover_sidebar, 1.0)], c, 1.0);
        add(format!("hovered {name} row"), fg, bg, 4.5);
    }
    let side = encoded(t.sidebar_bg);
    let selected = encoded(t.sidebar_selected_bg);
    add("selected row on sidebar".into(), selected, side, 3.0);
    let text = encoded(t.sidebar_selected_text);
    add("selected row text".into(), text, selected, 4.5);
    add("presence dot".into(), encoded(t.nav_presence), side, 3.0);
    out
}

#[test]
fn every_preset_reads_in_every_mode() {
    let mut failed = Vec::new();
    for id in PRESETS {
        let p = palette(id, None);
        for dark in [false, true] {
            let normal = table(&Theme::themed(dark, false, &p));
            let raised = table(&Theme::themed(dark, true, &p));
            for (contrast, lines) in [(false, &normal), (true, &raised)] {
                let mode = format!("dark={dark} contrast={contrast}");
                for ((name, ratio, min), (_, plain, _)) in lines.iter().zip(&normal) {
                    let what = format!("{}: {name} {mode}", id.name());
                    if ratio < min {
                        failed.push(format!("{what}: {ratio:.2} < {min}"));
                    }
                    if *ratio < plain - 0.001 {
                        failed.push(format!("{what}: {ratio:.2}, without it {plain:.2}"));
                    }
                }
            }
        }
    }
    assert!(failed.is_empty(), "\n{}", failed.join("\n"));
}
