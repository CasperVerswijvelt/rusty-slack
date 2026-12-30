//! Increase Contrast (phase 10 D8): borders reach 3:1, secondary and tertiary text 4.5:1, and the
//! normal theme is left as it was.

use rune::Color;
use rusty_slack::ui::theme::{PENDING_OPACITY, Theme};
use slack_core::{CUSTOM_SWATCHES, CustomTheme, PRESETS, Rgb, ThemeId, palette};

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
/// `frame`: the sidebar's and rail's lines too, which hold for the presets, not for any colour a
/// custom theme picks.
fn table(t: &Theme, frame: bool) -> Vec<Line> {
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
    let rows: [Ground; 6] = [
        ("pane", t.pane_bg, vec![]),
        ("hovered row", t.pane_bg, vec![(t.row_hover, 1.0)]),
        ("saved row", t.saved_row, vec![]),
        ("pinned row", t.pinned_row, vec![]),
        (
            "hovered saved row",
            t.saved_row,
            vec![(t.row_hover_tinted, 1.0)],
        ),
        (
            "hovered pinned row",
            t.pinned_row,
            vec![(t.row_hover_tinted, 1.0)],
        ),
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
            ("secondary text", under.clone(), t.text_secondary),
            ("timestamp", under.clone(), t.text_tertiary),
            // A table's header over the row: opaque, so the row's tint stays under it.
            ("table header words", with(t.table_head), t.text_strong),
            ("table header link", with(t.table_head), t.link),
            ("table header danger", with(t.table_head), t.danger),
        ] {
            let (fg, bg) = on(*base, &layers, fg, 1.0);
            add(format!("{name} on {row}"), fg, bg, 4.5);
        }
        for (name, fill, fg) in [
            ("mention", t.mention_tint, t.mention_text),
            ("code", t.code_fill, t.code_text),
        ] {
            let mut layers = with(t.table_head);
            layers.push((fill, 1.0));
            let (fg, bg) = on(*base, &layers, fg, 1.0);
            add(format!("table header {name} on {row}"), fg, bg, 4.5);
        }
        // A clip's position bar in a message on this row.
        for (name, part) in [("played", t.track_played), ("to play", t.track_rest)] {
            let (fg, bg) = on(*base, under, part, 1.0);
            add(format!("clip track {name} on {row}"), fg, bg, 3.0);
        }
        // The jump's tint. A hovered row draws its hover under it and another over it.
        let mut tint = with(t.row_flash);
        if row.starts_with("hovered") {
            tint.push((t.row_hover_flash, 1.0));
        }
        let over_tint = |top: Color| {
            let mut l = tint.clone();
            l.push((top, 1.0));
            l
        };
        for (name, layers, fg) in [
            ("link", tint.clone(), t.link_flash),
            ("code", over_tint(t.code_fill), t.code_text),
            ("danger text", tint.clone(), t.danger),
            ("mention", over_tint(t.mention_flash), t.mention_text),
        ] {
            let (fg, bg) = on(*base, &layers, fg, 1.0);
            add(format!("{name} flashing on {row}"), fg, bg, 4.5);
        }
    }
    // What has played is told apart from what has not.
    let (played, rest) = (encoded(t.track_played), encoded(t.track_rest));
    add("clip track played on to play".into(), played, rest, 1.4);
    // The list shown over the messages: its edge on what it covers.
    for (name, base) in [("pane", t.pane_bg), ("raised", t.pane_bg_raised)] {
        let (fg, bg) = on(base, &[], t.border_strong, 1.0);
        add(format!("list-over edge on {name}"), fg, bg, 3.0);
    }
    for (name, base, under) in [
        ("pane", t.pane_bg, vec![]),
        ("raised", t.pane_bg_raised, vec![]),
        ("popup", t.popup_bg, vec![]),
        // A selected row of the channel browser is a hovered one.
        ("selected row", t.pane_bg, vec![(t.hover_pane, 1.0)]),
        ("selected popup row", t.popup_bg, vec![(t.hover_pane, 1.0)]),
    ] {
        for (what, fg) in [("link", t.link), ("green text", t.success_text)] {
            // No link stands on a selected row of a popup.
            if what == "link" && name == "selected popup row" {
                continue;
            }
            let (fg, bg) = on(base, &under, fg, 1.0);
            add(format!("{what} on {name}"), fg, bg, 4.5);
        }
    }
    for (name, fg, fill) in [
        ("reaction count", t.text_strong, t.reaction_fill),
        (
            "own reaction count",
            t.reaction_own_text,
            t.reaction_own_fill,
        ),
    ] {
        let (fg, bg) = on(t.pane_bg, &[(fill, 1.0)], fg, 1.0);
        add(name.into(), fg, bg, 4.5);
    }
    for (name, under) in [("", vec![]), ("hovered ", vec![(t.hover_on_accent, 1.0)])] {
        let (fg, bg) = on(t.accent_blue, &under, t.on_accent, 1.0);
        add(format!("{name}unread bar label"), fg, bg, 4.5);
    }
    // The bar of an upload over a picture, on its own opaque track.
    let (fg, bg) = on(t.pane_bg, &[], t.accent_blue, 1.0);
    add("upload bar on its track".into(), fg, bg, 3.0);
    let (fg, bg) = on(t.highlight_yellow, &[], t.mention_text, 1.0);
    add("own mention".into(), fg, bg, 4.5);
    for (name, base) in [("raised", t.pane_bg_raised), ("popup", t.popup_bg)] {
        let (fg, bg) = on(base, &[], t.danger, 1.0);
        add(format!("danger text on {name}"), fg, bg, 4.5);
    }
    let (fg, bg) = on(t.pane_bg, &[], t.new_marker, 1.0);
    add("new marker".into(), fg, bg, 4.5);
    // A message being sent is one layer over the pane: its fills fade with its text.
    for (name, c, fill) in [
        ("mention", t.mention_text, Some(t.mention_tint)),
        ("body", t.text_body, None),
        ("secondary", t.text_secondary, None),
        ("timestamp", t.text_tertiary, None),
        ("link", t.link, None),
        ("code", t.code_text, Some(t.code_fill)),
    ] {
        let fill: Vec<_> = fill.map(|f| (f, PENDING_OPACITY)).into_iter().collect();
        let (fg, bg) = on(t.pane_bg, &fill, c, PENDING_OPACITY);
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
    if !frame {
        return out;
    }
    for (name, c) in [("read", t.sidebar_text), ("unread", t.sidebar_text_unread)] {
        let (fg, bg) = on(t.sidebar_bg, &[], c, t.muted_opacity);
        add(format!("muted {name} row"), fg, bg, 4.5);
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
    for (name, under) in [("", vec![]), ("hovered ", vec![(t.hover_sidebar, 1.0)])] {
        let (fg, bg) = on(t.sidebar_bg, &under, t.sidebar_danger, 1.0);
        add(format!("overdue label on {name}sidebar"), fg, bg, 4.5);
    }
    // On a blue row the dot is cut out: it touches the cut-out, and that the row.
    for (name, dot, cut, row) in [
        (
            "selected row",
            t.nav_presence,
            t.selected_cut,
            t.sidebar_selected_bg,
        ),
        ("suggestion", t.presence_active, t.on_accent, t.accent_blue),
    ] {
        let (dot, cut, row) = (encoded(dot), encoded(cut), encoded(row));
        add(
            format!("presence dot in its cut-out, {name}"),
            dot,
            cut,
            3.0,
        );
        add(format!("presence cut-out on {name}"), cut, row, 3.0);
    }
    // The rail's dot is cut out with a gutter in the frame colour, so that is what it touches.
    let (fg, bg) = (encoded(t.rail_presence), encoded(t.frame));
    add("presence dot on rail".into(), fg, bg, 3.0);
    // Focus rings, each on what it lies on. The message's focus bar takes the pane's colour.
    for (name, base, under) in [
        ("pane", t.pane_bg, vec![]),
        ("raised", t.pane_bg_raised, vec![]),
        ("popup", t.popup_bg, vec![]),
        ("composer", t.composer_fill, vec![]),
        ("hovered control", t.pane_bg, vec![(t.hover_pane, 1.0)]),
        ("hovered popup row", t.popup_bg, vec![(t.hover_pane, 1.0)]),
        ("hovered row", t.pane_bg, vec![(t.row_hover, 1.0)]),
        ("saved row", t.saved_row, vec![]),
        ("pinned row", t.pinned_row, vec![]),
        (
            "hovered saved row",
            t.saved_row,
            vec![(t.row_hover_tinted, 1.0)],
        ),
        (
            "hovered pinned row",
            t.pinned_row,
            vec![(t.row_hover_tinted, 1.0)],
        ),
        ("mention", t.highlight_yellow, vec![]),
    ] {
        let (fg, bg) = on(base, &under, t.focus_ring, 1.0);
        add(format!("ring on {name}"), fg, bg, 3.0);
        // The same, flashing from a jump.
        let mut flash = under.clone();
        flash.push((t.row_flash, 1.0));
        if name.starts_with("hovered ") && name.ends_with(" row") && !name.contains("popup") {
            flash.push((t.row_hover_flash, 1.0));
        }
        let (fg, bg) = on(base, &flash, t.focus_ring, 1.0);
        add(format!("ring on flashing {name}"), fg, bg, 3.0);
    }
    for (name, ring, base, under) in [
        ("rail", t.frame_ring, t.frame, vec![]),
        ("sidebar", t.sidebar_ring, t.sidebar_bg, vec![]),
        (
            "hovered sidebar row",
            t.sidebar_ring,
            t.sidebar_bg,
            vec![(t.hover_sidebar, 1.0)],
        ),
        (
            "selected row",
            t.selected_ring,
            t.sidebar_selected_bg,
            vec![],
        ),
        ("toast", t.toast_text, t.toast_bg, vec![]),
        ("red banner", t.on_danger, t.danger_fill, vec![]),
        ("blue bar", t.on_accent, t.accent_blue, vec![]),
        ("send button", t.send_text, t.send_bg, vec![]),
    ] {
        let (fg, bg) = on(base, &under, ring, 1.0);
        add(format!("ring on {name}"), fg, bg, 3.0);
    }
    out
}

/// A custom theme's dot reads on the rail too, picked or not.
#[test]
fn a_custom_theme_dot_reads_on_rail_and_sidebar() {
    let custom = |navigation, presence, sidebar_filled| CustomTheme {
        presence,
        sidebar_filled,
        ..CustomTheme::from_sidebar_color(navigation)
    };
    let mut failed = Vec::new();
    for navigation in CUSTOM_SWATCHES
        .into_iter()
        .chain([Rgb(255, 255, 255), Rgb(0, 0, 0)])
    {
        for presence in [None, Some(navigation), Some(Rgb(255, 255, 0))] {
            for sidebar_filled in [false, true] {
                let c = custom(navigation, presence, sidebar_filled);
                let p = palette(ThemeId::Custom, Some(&c));
                for dark in [false, true] {
                    let t = Theme::themed(dark, false, &p);
                    for (name, dot, bg) in [
                        ("selected cut-out", t.nav_presence, t.selected_cut),
                        ("rail", t.rail_presence, t.frame),
                        ("sidebar", t.nav_presence, t.sidebar_bg),
                    ] {
                        let r = contrast_of(encoded(dot), encoded(bg));
                        if r < 3.0 {
                            failed.push(format!("{name} {r:.2} dark={dark} {c:?}"));
                        }
                    }
                }
            }
        }
    }
    assert!(failed.is_empty(), "\n{}", failed.join("\n"));
}

#[test]
fn every_preset_reads_in_every_mode() {
    let mut failed = Vec::new();
    let presets = PRESETS.map(|id| (id.name().to_string(), palette(id, None), true));
    // Custom themes change the frame and the sidebar only: the pane's lines hold in them too.
    let custom = CUSTOM_SWATCHES.map(|c| {
        let p = palette(ThemeId::Custom, Some(&CustomTheme::from_sidebar_color(c)));
        (format!("custom {c:?}"), p, false)
    });
    for (_, p, _) in &presets {
        for (dark, contrast) in [(false, false), (false, true), (true, false), (true, true)] {
            let t = Theme::themed(dark, contrast, p);
            assert!(t.muted_opacity < 1.0, "muted rows look like the others");
        }
    }
    for (id, p, frame) in presets.into_iter().chain(custom) {
        for dark in [false, true] {
            let normal = table(&Theme::themed(dark, false, &p), frame);
            let raised = table(&Theme::themed(dark, true, &p), frame);
            for (contrast, lines) in [(false, &normal), (true, &raised)] {
                let mode = format!("dark={dark} contrast={contrast}");
                for ((name, ratio, min), (_, plain, _)) in lines.iter().zip(&normal) {
                    let what = format!("{id}: {name} {mode}");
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
