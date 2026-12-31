//! Increase Contrast (phase 10 D8): borders reach 3:1, secondary and tertiary text 4.5:1, and the
//! normal theme is left as it was.

use rune::Color;
use rusty_slack::ui::theme::{PENDING_OPACITY, Theme};
use slack_core::{CUSTOM_SWATCHES, CustomTheme, PRESETS, Rgb, ThemeId, palette, parse_theme};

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

/// The opaque colours of `layers`, drawn one over the other on the opaque `base`, each step a
/// pixel of 8 bits a channel.
fn blend(base: Color, layers: &[(Color, f32)]) -> [f32; 3] {
    layers.iter().fold(encoded(base), |under, &(c, opacity)| {
        let (top, a) = (encoded(c), c.a * opacity);
        std::array::from_fn(|i| ((top[i] * a + under[i] * (1.0 - a)) * 255.0).round() / 255.0)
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
    // The latest pill, with new messages and without.
    for (name, under) in [("", vec![]), ("hovered ", vec![(t.hover_pane, 1.0)])] {
        let (fg, bg) = on(t.pane_bg, &under, t.text_strong, 1.0);
        add(format!("{name}latest pill"), fg, bg, 4.5);
    }
    for (name, under) in [("", vec![]), ("hovered ", vec![(t.hover_on_accent, 1.0)])] {
        let (fg, bg) = on(t.accent_blue, &under, t.on_accent, 1.0);
        add(format!("{name}new messages pill"), fg, bg, 4.5);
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
        ("toast", t.toast_text, t.toast_bg, vec![]),
        ("red banner", t.on_danger, t.danger_fill, vec![]),
        ("blue bar", t.on_accent, t.accent_blue, vec![]),
        ("send button", t.send_text, t.send_bg, vec![]),
    ] {
        let (fg, bg) = on(base, &under, ring, 1.0);
        add(format!("ring on {name}"), fg, bg, 3.0);
    }
    // What has its own ground on the pane's colours whatever the theme.
    let (fg, bg) = on(t.accent_blue, &[], t.on_accent, 1.0);
    add("suggestion dot cut-out".into(), fg, bg, 3.0);
    let (dot, cut) = (encoded(t.presence_active), encoded(t.on_accent));
    add(
        "presence dot in its cut-out, suggestion".into(),
        dot,
        cut,
        3.0,
    );
    out
}

/// What the sidebar, the rail and the title bar draw, each on the ground it is really drawn on:
/// plain, hovered, selected and muted rows.
fn chrome(t: &Theme) -> Vec<Line> {
    let mut out: Vec<Line> = Vec::new();
    let mut add = |name: &str, base: Color, layers: &[Color], fg: Color, opacity: f32, min: f32| {
        let mut all: Vec<_> = layers.iter().map(|&c| (c, 1.0)).collect();
        let bg = blend(base, &all);
        all.push((fg, opacity));
        out.push((name.to_string(), contrast_of(blend(base, &all), bg), min));
    };
    let side = t.sidebar_bg;
    for (row, under) in [("plain", vec![]), ("hovered", vec![t.hover_sidebar])] {
        // Rows, section headers, icons, tabs and the second lines of the side lists. A muted
        // row is these under the pointer.
        add(
            &format!("text, {row}"),
            side,
            &under,
            t.sidebar_text,
            1.0,
            4.5,
        );
        add(
            &format!("unread text, {row}"),
            side,
            &under,
            t.sidebar_text_unread,
            1.0,
            4.5,
        );
        add(
            &format!("message preview, {row}"),
            side,
            &under,
            t.sidebar_text,
            t.preview_opacity,
            4.5,
        );
        add(
            &format!("overdue label, {row}"),
            side,
            &under,
            t.sidebar_danger,
            1.0,
            4.5,
        );
        add(
            &format!("presence dot, {row}"),
            side,
            &under,
            t.nav_presence,
            1.0,
            3.0,
        );
        add(
            &format!("unread dot and drop line, {row}"),
            side,
            &under,
            t.sidebar_mark(),
            1.0,
            3.0,
        );
        add(
            &format!("ring, {row}"),
            side,
            &under,
            t.sidebar_ring,
            1.0,
            3.0,
        );
    }
    // What is made for the pane and drawn on the sidebar: the line under a side list, and the
    // ring around the shown tab and the "Find a DM" field.
    let made = t.for_sidebar();
    for (row, under) in [("plain", vec![]), ("hovered", vec![t.hover_sidebar])] {
        add(
            &format!("footer line, {row}"),
            side,
            &under,
            made.text_tertiary,
            1.0,
            4.5,
        );
        add(
            &format!("ring of a tab and a field, {row}"),
            side,
            &under,
            made.focus_ring,
            1.0,
            3.0,
        );
    }
    // The sidebar grip's ring, on both sides of it. Where no colour reaches 3:1 on both, it
    // holds it on the pane (the thread's grip has this colour too) and takes what that leaves.
    let best = (0..=255u32)
        .map(|v| encoded(Color::srgb(v * 0x010101)))
        .filter(|&grey| contrast_of(grey, encoded(t.pane_bg)) >= 3.0)
        .map(|grey| contrast_of(grey, encoded(side)))
        .fold(0.0, f32::max);
    for (name, ground, min) in [("sidebar", side, best.min(3.0)), ("pane", t.pane_bg, 3.0)] {
        let name = format!("sidebar grip ring on the {name}");
        add(&name, ground, &[], t.grip_ring(), 1.0, min);
    }
    add("muted row", side, &[], t.sidebar_text, t.muted_opacity, 4.5);
    add(
        "muted unread row",
        side,
        &[],
        t.sidebar_text_unread,
        t.muted_opacity,
        4.5,
    );
    let retry = t.read_on_sidebar(t.text_strong, t.hover_sidebar, 4.5);
    add("retry button", side, &[], retry, 1.0, 4.5);
    add(
        "retry button, hovered",
        side,
        &[t.hover_sidebar],
        retry,
        1.0,
        4.5,
    );
    // The Unreads switch: its track shows, or else its edge does, and its white knob on it.
    for (state, fill) in [("on", t.accent_blue), ("off", t.checkbox_border)] {
        let (track, edge) = t.switch_on_sidebar(fill);
        let shown = if edge.a > 0.0 { edge } else { track };
        add(&format!("switch {state}"), side, &[], shown, 1.0, 3.0);
        add(
            &format!("switch knob {state}"),
            track,
            &[],
            Color::WHITE,
            1.0,
            3.0,
        );
    }
    let sel = t.sidebar_selected_bg;
    add("selected row", sel, &[], t.sidebar_selected_text, 1.0, 4.5);
    add(
        "selected letter tile",
        sel,
        &[t.selected_tile],
        t.sidebar_selected_text,
        1.0,
        4.5,
    );
    add("selected ring", sel, &[], t.selected_ring, 1.0, 3.0);
    add(
        "presence dot in its cut-out",
        t.selected_cut,
        &[],
        t.nav_presence,
        1.0,
        3.0,
    );
    add("letter tile", t.badge_bg, &[], t.badge_text, 1.0, 4.5);
    // The rail and the title bar.
    let (frame, white, tile, hover) = (t.frame, t.frame_text, t.rail_selected_tile, t.hover_rail);
    add("rail caption", frame, &[], white, 1.0, 4.5);
    add(
        "rail and title bar icon, hovered",
        frame,
        &[hover],
        white,
        1.0,
        3.0,
    );
    add("rail icon, selected", frame, &[tile], white, 1.0, 3.0);
    add(
        "rail icon, selected and hovered",
        frame,
        &[tile, hover],
        white,
        1.0,
        3.0,
    );
    let (letter, letter_hover) = (t.rail_letter_tile, t.hover_rail_letter);
    add("tile letter", frame, &[letter], white, 1.0, 4.5);
    add(
        "tile letter, hovered",
        frame,
        &[letter_hover, letter],
        white,
        1.0,
        4.5,
    );
    add("active workspace ring", frame, &[], t.rail_ring, 1.0, 3.0);
    add("rail ring", frame, &[], t.frame_ring, 1.0, 3.0);
    add("rail presence dot", frame, &[], t.rail_presence, 1.0, 3.0);
    // The search field of the title bar.
    let field = t.popup_bg;
    for (row, under) in [("plain", vec![]), ("hovered", vec![t.row_hover])] {
        add(
            &format!("search hint, {row}"),
            field,
            &under,
            t.text_tertiary,
            1.0,
            4.5,
        );
        add(
            &format!("search words, {row}"),
            field,
            &under,
            t.text_strong,
            1.0,
            4.5,
        );
        add(
            &format!("search icon, {row}"),
            field,
            &under,
            t.text_secondary,
            1.0,
            3.0,
        );
    }
    out
}

/// Sidebar colours that are hard to derive from: greys, hues at three lightnesses, and the
/// published imports of `slack-themes.md`; with nothing picked, and with colours at and close to
/// the sidebar's.
fn spread() -> Vec<CustomTheme> {
    let mut colors: Vec<Rgb> = [0x00, 0x05, 0x40, 0x77, 0x80, 0xc0, 0xfa, 0xff]
        .map(|v| Rgb(v, v, v))
        .to_vec();
    for (r, g, b) in [
        (1, 0, 0),
        (1, 1, 0),
        (0, 1, 0),
        (0, 1, 1),
        (0, 0, 1),
        (1, 0, 1),
    ] {
        for (low, high) in [(0x00, 0x60), (0x00, 0xff), (0xc0, 0xff)] {
            let c = |on: u8| if on == 1 { high } else { low };
            colors.push(Rgb(c(r), c(g), c(b)));
        }
    }
    colors.extend(CUSTOM_SWATCHES);
    let mut all = Vec::new();
    for navigation in colors {
        let near = |v: u8| if v < 0x80 { v + 0x10 } else { v - 0x10 };
        let close = Rgb(near(navigation.0), near(navigation.1), near(navigation.2));
        for picked in [None, Some(navigation), Some(close)] {
            for sidebar_filled in [false, true] {
                all.push(CustomTheme {
                    navigation,
                    selected: picked,
                    presence: picked,
                    badge: picked,
                    sidebar_filled,
                });
            }
        }
    }
    // Dracula and Catppuccin Mocha.
    for text in [
        "#282A36,#44475A,#50FA7B,#FF5555",
        "#1E1E2E,#F8F8FA,#CBA6F7,#1E1E2E,#11111B,#CDD6F4,#CBA6F7,#EBA0AC,#1E1E2E,#CDD6F4",
    ] {
        let shared = parse_theme(text).expect("a theme");
        all.push(CustomTheme::from_shared(&shared, None));
    }
    all
}

#[test]
fn any_custom_theme_reads_on_sidebar_rail_and_title_bar() {
    // Per line: how often it fails, its worst ratio and where.
    let mut failed = std::collections::BTreeMap::<String, (u32, f32, String)>::new();
    for c in spread() {
        let p = palette(ThemeId::Custom, Some(&c));
        for (dark, contrast) in [(false, false), (false, true), (true, false), (true, true)] {
            let t = Theme::themed(dark, contrast, &p);
            // A muted row stays weaker than a plain one where the ratio leaves room.
            let plain = contrast_of(encoded(t.sidebar_text), encoded(t.sidebar_bg));
            assert!(plain < 5.5 || t.muted_opacity < 1.0, "muted {c:?}");
            for (name, ratio, min) in chrome(&t) {
                if ratio < min {
                    let e = failed.entry(name).or_insert((0, 99.0, String::new()));
                    e.0 += 1;
                    if ratio < e.1 {
                        e.1 = ratio;
                        e.2 = format!("dark={dark} contrast={contrast} {c:?}");
                    }
                }
            }
        }
    }
    let lines: Vec<String> = (failed.into_iter())
        .map(|(name, (n, r, at))| format!("{name}: {n} times, worst {r:.2} {at}"))
        .collect();
    assert!(lines.is_empty(), "\n{}", lines.join("\n"));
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
    let presets = PRESETS.map(|id| (id.name().to_string(), palette(id, None)));
    for (_, p) in &presets {
        for (dark, contrast) in [(false, false), (false, true), (true, false), (true, true)] {
            let t = Theme::themed(dark, contrast, p);
            assert!(t.muted_opacity < 1.0, "muted rows look like the others");
        }
    }
    for (id, p) in presets {
        for dark in [false, true] {
            let lines = |contrast| {
                let t = Theme::themed(dark, contrast, &p);
                [table(&t), chrome(&t)].concat()
            };
            let (normal, raised) = (lines(false), lines(true));
            for (contrast, lines) in [(false, &normal), (true, &raised)] {
                let mode = format!("dark={dark} contrast={contrast}");
                for ((name, ratio, min), (_, plain, _)) in lines.iter().zip(&normal) {
                    let what = format!("{id}: {name} {mode}");
                    if ratio < min {
                        failed.push(format!("{what}: {ratio:.2} < {min}"));
                    }
                    // A track that shows better on the sidebar leaves its knob less.
                    if *ratio < plain - 0.001 && !name.starts_with("switch knob") {
                        failed.push(format!("{what}: {ratio:.2}, without it {plain:.2}"));
                    }
                }
            }
        }
    }
    assert!(failed.is_empty(), "\n{}", failed.join("\n"));
}
