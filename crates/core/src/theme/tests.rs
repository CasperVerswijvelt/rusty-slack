use super::*;

/// The palette of the old single sidebar colour.
fn sidebar_palette(c: Rgb) -> Palette {
    palette(ThemeId::Custom, Some(&CustomTheme::from_sidebar_color(c)))
}

fn values(p: &Palette) -> [(&'static str, u32); 19] {
    [
        ("frame", p.frame),
        ("frame_dark", p.frame_dark),
        ("sidebar_bg", p.sidebar_bg),
        ("sidebar_text", p.sidebar_text),
        ("sidebar_text_strong", p.sidebar_text_strong),
        ("hover", p.hover),
        ("selected_bg", p.selected_bg),
        ("selected_text", p.selected_text),
        ("rail_selected_tile", p.rail_selected_tile),
        ("rail_hover", p.rail_hover),
        ("sidebar_bg_dark", p.sidebar_bg_dark),
        ("sidebar_text_dark", p.sidebar_text_dark),
        ("hover_dark", p.hover_dark),
        ("underline", p.underline),
        ("underline_dark", p.underline_dark),
        ("badge_bg", p.badge_bg),
        ("badge_bg_dark", p.badge_bg_dark),
        ("badge_text", p.badge_text),
        ("badge_text_dark", p.badge_text_dark),
    ]
}

fn rgb(v: u32) -> Rgb {
    Rgb((v >> 24) as u8, (v >> 16) as u8, (v >> 8) as u8)
}

#[test]
fn custom_sidebar_derives_readable_text() {
    let mut colours = vec![
        Rgb(128, 128, 128),
        Rgb(255, 255, 0),
        Rgb(255, 255, 255),
        Rgb(0, 0, 0),
        Rgb(119, 119, 119),
        Rgb(255, 0, 0),
        Rgb(0, 128, 0),
        Rgb(0, 0, 255),
        Rgb(0xf2, 0xc7, 0x44),
    ];
    colours.extend(CUSTOM_SWATCHES);
    for r in 0..=4u8 {
        for g in 0..=4u8 {
            for b in 0..=4u8 {
                colours.push(Rgb(r * 63, g * 63, b * 63));
            }
        }
    }
    for c in colours {
        let p = sidebar_palette(c);
        let bg = rgb(p.sidebar_bg);
        assert_eq!(bg, c);
        for (name, v) in [("text", p.sidebar_text), ("strong", p.sidebar_text_strong)] {
            assert!(rgb(v).contrast(bg) >= 4.5, "{name} on {}", c.to_hex());
        }
        for bg in [rgb(p.frame), rgb(p.frame_dark), rgb(p.selected_bg)] {
            assert!(
                rgb(p.selected_text).contrast(bg) >= 4.5,
                "white on {}",
                bg.to_hex()
            );
        }
    }
}

#[test]
fn presets_have_all_tokens() {
    for id in PRESETS {
        let p = palette(id, None);
        for (name, v) in values(&p) {
            assert_ne!(v, 0, "{} {name}", id.name());
        }
        // Solid values are opaque; overlays are translucent.
        for v in [
            p.frame,
            p.frame_dark,
            p.sidebar_bg,
            p.sidebar_text,
            p.selected_bg,
        ] {
            assert_eq!(v & 0xff, 0xff, "{}", id.name());
        }
        for v in [p.hover, p.hover_dark, p.rail_selected_tile, p.rail_hover] {
            assert!(v & 0xff < 0xff, "{}", id.name());
        }
        let bg = rgb(p.sidebar_bg);
        assert!(rgb(p.sidebar_text).contrast(bg) >= 4.5, "{}", id.name());
        assert!(
            rgb(p.sidebar_text_strong).contrast(bg) >= 4.5,
            "{}",
            id.name()
        );
        assert!(WHITE.contrast(rgb(p.frame)) >= 4.5, "{}", id.name());
        assert!(WHITE.contrast(rgb(p.selected_bg)) >= 4.5, "{}", id.name());
    }
    let colours: std::collections::HashSet<u32> =
        PRESETS.iter().map(|&i| palette(i, None).frame).collect();
    assert_eq!(colours.len(), PRESETS.len(), "each preset looks different");
}

/// L* of CIELAB: how light a colour looks.
fn lstar(c: Rgb) -> f64 {
    let y = c.luminance();
    if y > 0.008856 {
        116.0 * y.cbrt() - 16.0
    } else {
        903.3 * y
    }
}

/// Every preset, then custom colours that are hard to derive from.
fn every_palette() -> Vec<(String, Palette)> {
    let awkward = [
        Rgb(255, 255, 255),
        Rgb(0, 0, 0),
        Rgb(255, 255, 0),
        Rgb(0, 0, 255),
        Rgb(128, 128, 128),
        // Greys a badge tinted from them can land on.
        Rgb(0x61, 0x61, 0x61),
        Rgb(0x56, 0x56, 0x56),
    ];
    let mut all: Vec<_> = PRESETS
        .iter()
        .map(|&id| (id.name().to_string(), palette(id, None)))
        .collect();
    for c in awkward.into_iter().chain(CUSTOM_SWATCHES) {
        all.push((c.to_hex(), sidebar_palette(c)));
    }
    all
}

#[test]
fn every_theme_reads_in_light_and_dark() {
    // The pane and the unread sidebar text of the app's tokens.
    let (pane_light, pane_dark) = (WHITE, Rgb(0x1a, 0x1d, 0x21));
    let unread_dark = Rgb(0xf8, 0xf8, 0xf8);
    for (name, p) in every_palette() {
        let check = |what: &str, fg: Rgb, bg: Rgb, min: f64| {
            let r = fg.contrast(bg);
            assert!(r >= min, "{name}: {what} {r:.2} < {min}");
        };
        let (light, dark) = (rgb(p.sidebar_bg), rgb(p.sidebar_bg_dark));
        check("text", rgb(p.sidebar_text), light, 4.5);
        check("strong text", rgb(p.sidebar_text_strong), light, 4.5);
        check("dark text", rgb(p.sidebar_text_dark), dark, 4.5);
        check("dark unread text", unread_dark, dark, 4.5);
        check(
            "selected row",
            rgb(p.selected_text),
            rgb(p.selected_bg),
            4.5,
        );
        check("badge", rgb(p.badge_text), rgb(p.badge_bg), 4.5);
        check(
            "dark badge",
            rgb(p.badge_text_dark),
            rgb(p.badge_bg_dark),
            4.5,
        );
        // Loading shapes and letter tiles stand out from the sidebar.
        check("badge on sidebar", rgb(p.badge_bg), light, 3.0);
        check("dark badge on sidebar", rgb(p.badge_bg_dark), dark, 3.0);
        check("rail", WHITE, rgb(p.frame), 4.5);
        check("dark rail", WHITE, rgb(p.frame_dark), 4.5);
        check("underline", rgb(p.underline), pane_light, 3.0);
        check("dark underline", rgb(p.underline_dark), pane_dark, 3.0);
    }
}

#[test]
fn any_custom_sidebar_keeps_its_badges_visible() {
    for r in 0..=15u8 {
        for g in 0..=15u8 {
            for b in 0..=15u8 {
                let c = Rgb(r * 17, g * 17, b * 17);
                let p = sidebar_palette(c);
                let badge = rgb(p.badge_bg);
                assert!(badge.contrast(c) >= 3.0, "sidebar {}", c.to_hex());
                assert!(badge.contrast(WHITE) >= 2.0, "pane {}", c.to_hex());
                assert!(
                    rgb(p.badge_text).contrast(badge) >= 4.5,
                    "text {}",
                    c.to_hex()
                );
            }
        }
    }
}

#[test]
fn every_dark_sidebar_is_as_light_as_aubergines() {
    let want = lstar(Rgb(0x21, 0x13, 0x25));
    for (name, p) in every_palette() {
        let c = rgb(p.sidebar_bg_dark);
        let got = lstar(c);
        assert!(
            (got - want).abs() < 0.6,
            "{name}: {} is {got:.2}",
            c.to_hex()
        );
    }
}

#[test]
fn a_preset_tints_the_dark_sidebar_with_its_own_hue() {
    let bg = |id| rgb(palette(id, None).sidebar_bg_dark);
    let jade = bg(ThemeId::Jade);
    assert!(jade.1 > jade.0 && jade.1 > jade.2, "{}", jade.to_hex());
    let orange = bg(ThemeId::Clementine);
    assert!(
        orange.0 > orange.1 && orange.1 > orange.2,
        "{}",
        orange.to_hex()
    );
}

#[test]
fn greys_get_no_hue() {
    let greys = [
        palette(ThemeId::Gray, None),
        sidebar_palette(Rgb(255, 255, 255)),
        sidebar_palette(Rgb(0, 0, 0)),
        sidebar_palette(Rgb(128, 128, 128)),
        // Almost white, which HSL calls fully saturated.
        sidebar_palette(Rgb(255, 254, 254)),
    ];
    for p in greys {
        for v in [
            p.sidebar_bg_dark,
            p.sidebar_text_dark,
            p.underline_dark,
            p.badge_bg,
            p.badge_bg_dark,
        ] {
            let c = rgb(v);
            assert!(c.0 == c.1 && c.1 == c.2, "{}", c.to_hex());
        }
    }
}

#[test]
fn aubergine_keeps_the_shipped_values() {
    let p = palette(ThemeId::Aubergine, None);
    let got = [
        p.sidebar_bg,
        p.sidebar_bg_dark,
        p.sidebar_text,
        p.sidebar_text_dark,
        p.hover_dark,
        p.underline,
        p.underline_dark,
        p.badge_bg,
        p.badge_bg_dark,
        p.badge_text,
        p.badge_text_dark,
    ];
    let want = [
        0xefe9f0ff, 0x211325ff, 0x5e345eff, 0xbda9c3ff, 0xefe1f514, 0x611f69ff, 0xe3ceebff,
        0x83388aff, 0xcfa1deff, 0xf9edffff, 0x200221ff,
    ];
    assert_eq!(got, want);
}

#[test]
fn custom_without_a_colour_is_aubergine() {
    assert_eq!(
        palette(ThemeId::Custom, None),
        palette(ThemeId::Aubergine, None)
    );
}

#[test]
fn hex_parses_six_digits_only() {
    assert_eq!(Rgb::from_hex("#1A2b3C"), Some(Rgb(0x1a, 0x2b, 0x3c)));
    assert_eq!(Rgb::from_hex(" 1a2b3c "), Some(Rgb(0x1a, 0x2b, 0x3c)));
    for bad in ["", "#", "#12345", "#1234567", "#12345g", "red", "##123456"] {
        assert_eq!(Rgb::from_hex(bad), None, "{bad}");
    }
    assert_eq!(Rgb(1, 2, 3).to_hex(), "#010203");
}

/// The palettes `origin/main` draws for one sidebar colour: the 12 swatches, white, black and
/// mid grey, each field in the order of `values`. A hover its text did not read on is weaker or
/// turned since.
#[rustfmt::skip]
const OLD_SIDEBAR: [(&str, [u32; 19]); 15] = [
    ("#4a154b", [0x230a23ff, 0x190719ff, 0x4a154bff, 0xe4dce4ff, 0xffffffff, 0xffffff21, 0x852687ff, 0xffffffff, 0xffffff40, 0xffffff26, 0x231224ff, 0xc1a8c2ff, 0xf4dff414, 0x230a23ff, 0xe9cceaff, 0xb249b4ff, 0xdb9cdcff, 0xffffffff, 0x200221ff]),
    ("#e01e5a", [0xb31848ff, 0x7d1132ff, 0xe01e5aff, 0xffffffff, 0xffffffff, 0x00000021, 0xe01f59ff, 0xffffffff, 0xffffff40, 0xffffff26, 0x251318ff, 0xc3a9b1ff, 0xf5e1e714, 0xb31848ff, 0xebced7ff, 0x481d2aff, 0xdea0b3ff, 0xffecf2ff, 0x25020dff]),
    ("#d96f1c", [0x3b1e08ff, 0x291506ff, 0xd96f1cff, 0x1d1c1dff, 0x1d1c1dff, 0x1d1c1d13, 0x68350dff, 0xffffffff, 0xffffff40, 0xffffff26, 0x1f1710ff, 0xbdada0ff, 0xf2e3d814, 0x3b1e08ff, 0xe6d1c2ff, 0x593b24ff, 0xd5a886ff, 0xffeee2ff, 0x180c01ff]),
    ("#f2c744", [0x7b5f09ff, 0x564306ff, 0xf2c744ff, 0x3d3623ff, 0x1d1c1dff, 0x1d1c1d21, 0x8f6d0aff, 0xffffffff, 0xffffff40, 0xffffff26, 0x1b180eff, 0xb7af98ff, 0xeee5cc14, 0x7b5f09ff, 0xe0d5b2ff, 0x645629ff, 0xc8af64ff, 0xfff1c4ff, 0x130e01ff]),
    ("#2eb67d", [0x0a281bff, 0x071c13ff, 0x2eb67dff, 0x20332bff, 0x1d1c1dff, 0x1d1c1d14, 0x145037ff, 0xffffffff, 0xffffff40, 0xffffff26, 0x0e1b15ff, 0x97b7a9ff, 0xcaeddf14, 0x0a281bff, 0xb1dfccff, 0x265c45ff, 0x58c597ff, 0xbdffe4ff, 0x01120bff]),
    ("#0f7b6c", [0x094e44ff, 0x063730ff, 0x0f7b6cff, 0xffffffff, 0xffffffff, 0xffffff12, 0x0d796cff, 0xffffffff, 0xffffff40, 0xffffff26, 0x0e1a19ff, 0x96b6b2ff, 0xc9ede814, 0x094e44ff, 0xafded8ff, 0x102824ff, 0x53c3b3ff, 0xb5fff5ff, 0x01120fff]),
    ("#36c5f0", [0x08546bff, 0x063b4bff, 0x36c5f0ff, 0x21353dff, 0x1d1c1dff, 0x1d1c1d21, 0x0c7a9bff, 0xffffffff, 0xffffff40, 0xffffff26, 0x0f1a1dff, 0x9db3baff, 0xd3eaf014, 0x08546bff, 0xbcdae4ff, 0x2c5d6cff, 0x78bbcfff, 0xd9f6ffff, 0x011115ff]),
    ("#1264a3", [0x0d4875ff, 0x093252ff, 0x1264a3ff, 0xdbe8f1ff, 0xffffffff, 0x00000021, 0x1576bfff, 0xffffffff, 0xffffff40, 0xffffff26, 0x111920ff, 0xa2b2beff, 0xd9e8f214, 0x0d4875ff, 0xc4d8e7ff, 0x0b131aff, 0x8cb6d7ff, 0xe5f3ffff, 0x02101aff]),
    ("#3f3aa0", [0x302c7bff, 0x221f56ff, 0x3f3aa0ff, 0xe2e1f1ff, 0xffffffff, 0xffffff21, 0x6661c6ff, 0xffffffff, 0xffffff40, 0xffffff26, 0x17162aff, 0xafadc6ff, 0xe5e4f614, 0x302c7bff, 0xd4d3edff, 0x928fd1ff, 0xaeace2ff, 0x000000ff, 0x06043dff]),
    ("#8b4db8", [0x703c96ff, 0x4e2a69ff, 0x8b4db8ff, 0xffffffff, 0xffffffff, 0xffffff19, 0x9358beff, 0xffffffff, 0xffffff40, 0xffffff26, 0x1e1426ff, 0xb9aac4ff, 0xede2f514, 0x703c96ff, 0xe0cfebff, 0x2a1638ff, 0xc7a4dfff, 0xf8edffff, 0x1a032bff]),
    ("#616161", [0x484848ff, 0x323232ff, 0x616161ff, 0xe7e7e7ff, 0xffffffff, 0x00000021, 0x6f6f6fff, 0xffffffff, 0xffffff40, 0xffffff26, 0x181818ff, 0xafafafff, 0xe6e6e614, 0x484848ff, 0xd5d5d5ff, 0x131313ff, 0xb1b1b1ff, 0xf1f1f1ff, 0x0f0f0fff]),
    ("#1a1d21", [0x040404ff, 0x030303ff, 0x1a1d21ff, 0xdddddeff, 0xffffffff, 0xffffff21, 0x3c434cff, 0xffffffff, 0xffffff40, 0xffffff26, 0x181818ff, 0xafafafff, 0xe6e6e614, 0x040404ff, 0xd5d5d5ff, 0x686868ff, 0xb1b1b1ff, 0xf1f1f1ff, 0x0f0f0fff]),
    ("#ffffff", [0x767676ff, 0x535353ff, 0xffffffff, 0x3f3e3fff, 0x1d1c1dff, 0x1d1c1d21, 0x6f6f6fff, 0xffffffff, 0xffffff40, 0xffffff26, 0x181818ff, 0xafafafff, 0xe6e6e614, 0x767676ff, 0xd5d5d5ff, 0x575757ff, 0xb1b1b1ff, 0xf1f1f1ff, 0x0f0f0fff]),
    ("#000000", [0x000000ff, 0x000000ff, 0x000000ff, 0xd9d9d9ff, 0xffffffff, 0xffffff21, 0x262626ff, 0xffffffff, 0xffffff40, 0xffffff26, 0x181818ff, 0xafafafff, 0xe6e6e614, 0x000000ff, 0xd5d5d5ff, 0x5a5a5aff, 0xb1b1b1ff, 0xf1f1f1ff, 0x0f0f0fff]),
    ("#808080", [0x272727ff, 0x1b1b1bff, 0x808080ff, 0x131313ff, 0x000000ff, 0xffffff21, 0x404040ff, 0xffffffff, 0xffffff40, 0xffffff26, 0x181818ff, 0xafafafff, 0xe6e6e614, 0x272727ff, 0xd5d5d5ff, 0x373737ff, 0xb1b1b1ff, 0xf1f1f1ff, 0x0f0f0fff]),
];

/// The letter tile on their selected rows: `origin/main`'s white at 25%, weakened until the
/// letter reads, or black where none does.
#[rustfmt::skip]
const OLD_TILES: [(&str, u32); 15] = [
    ("#4a154b", 0xffffff24), ("#e01e5a", 0x00000040), ("#d96f1c", 0xffffff20),
    ("#f2c744", 0x00000040), ("#2eb67d", 0xffffff1f), ("#0f7b6c", 0xffffff15),
    ("#36c5f0", 0x00000040), ("#1264a3", 0x00000040), ("#3f3aa0", 0xffffff10),
    ("#8b4db8", 0x00000040), ("#616161", 0x00000040), ("#1a1d21", 0xffffff1d),
    ("#ffffff", 0x00000040), ("#000000", 0xffffff1e), ("#808080", 0xffffff1e),
];

#[test]
fn old_sidebar_color_draws_the_same() {
    for (hex, want) in OLD_SIDEBAR {
        let p = sidebar_palette(Rgb::from_hex(hex).unwrap());
        for ((name, got), want) in values(&p).into_iter().zip(want) {
            assert_eq!(got, want, "{hex} {name}");
        }
        let tile = OLD_TILES.iter().find(|t| t.0 == hex).map(|t| t.1);
        assert_eq!(Some(p.selected_tile), tile, "{hex}");
        assert_eq!((p.count_bg, p.count_text), (None, None));
    }
}

#[test]
fn a_muted_row_is_dimmer_and_still_reads() {
    for id in PRESETS {
        let p = palette(id, None);
        for dark in [false, true] {
            let (bg, text) = if dark {
                (p.sidebar_bg_dark, p.sidebar_text_dark)
            } else {
                (p.sidebar_bg, p.sidebar_text)
            };
            let (bg, text) = (rgb(bg), rgb(text));
            let mut last = 0.0;
            for contrast in [false, true] {
                let alpha = p.muted_opacity(dark, contrast);
                let name = format!("{} dark={dark} contrast={contrast}", id.name());
                assert!(alpha < 1.0 && alpha > last, "{name}: {alpha}");
                let r = bg.mix(text, f64::from(alpha)).contrast(bg);
                assert!(r >= 4.5, "{name}: {r:.2}");
                last = alpha;
            }
        }
    }
}

#[test]
fn an_unreadable_custom_presence_is_corrected_when_drawn_only() {
    for (navigation, picked) in [
        (Rgb(255, 255, 255), Rgb(255, 255, 0)),
        (Rgb(0, 0, 0), Rgb(0, 0, 0)),
        (Rgb(0x61, 0x1f, 0x69), Rgb(0x61, 0x1f, 0x69)),
    ] {
        for sidebar_filled in [false, true] {
            let custom = CustomTheme {
                presence: Some(picked),
                sidebar_filled,
                ..CustomTheme::from_sidebar_color(navigation)
            };
            let p = palette(ThemeId::Custom, Some(&custom));
            for (dot, bg) in [
                (p.presence, p.sidebar_bg),
                (p.presence_dark, p.sidebar_bg_dark),
            ] {
                assert!(rgb(dot.unwrap()).contrast(rgb(bg)) >= 3.0, "{custom:?}");
            }
            assert_eq!(custom.presence, Some(picked));
            assert_eq!(custom.colors()[2], picked);
        }
    }
    // A readable one is drawn as picked.
    let green = Rgb(0x00, 0x7a, 0x5a);
    let custom = CustomTheme {
        presence: Some(green),
        ..CustomTheme::from_preset(ThemeId::Aubergine)
    };
    let p = palette(ThemeId::Custom, Some(&custom));
    assert_eq!(p.presence, Some(green.rgba(255)));
}

#[test]
fn the_selected_row_stands_out_from_the_dark_sidebar() {
    for (name, p) in every_palette() {
        let fill = rgb(p.selected_bg_dark);
        assert!(fill.contrast(rgb(p.sidebar_bg_dark)) >= 3.0, "{name}");
        assert!(rgb(p.selected_text).contrast(fill) >= 4.5, "{name}");
    }
}

/// Every channel at 0, 51, ... 255, and the greys where neither black nor white reads well.
fn grid() -> Vec<Rgb> {
    let mut all = vec![Rgb(0x75, 0x75, 0x75), Rgb(0x77, 0x77, 0x77)];
    for r in 0..=5u8 {
        for g in 0..=5u8 {
            for b in 0..=5u8 {
                all.push(Rgb(r * 51, g * 51, b * 51));
            }
        }
    }
    all
}

/// The `0xRRGGBBAA` overlay `top` as drawn over `under`.
fn over(top: u32, under: Rgb) -> Rgb {
    under.mix(rgb(top), f64::from(top & 0xff) / 255.0)
}

#[test]
fn any_custom_theme_reads() {
    let grid = grid();
    let n = grid.len();
    for (i, &navigation) in grid.iter().enumerate() {
        for sidebar_filled in [false, true] {
            // Each picked colour walks the whole grid at its own pace.
            for k in 0..8 {
                let c = CustomTheme {
                    navigation,
                    selected: Some(grid[(i * 7 + k * 29) % n]),
                    presence: Some(grid[(i * 11 + k * 31) % n]),
                    badge: Some(grid[(i * 13 + k * 27) % n]),
                    sidebar_filled,
                };
                let p = palette(ThemeId::Custom, Some(&c));
                let check = |what: &str, fg: u32, bg: Rgb| {
                    let r = rgb(fg).contrast(bg);
                    assert!(r >= 4.5, "{what} {r:.2}: {c:?}");
                };
                let (light, dark) = (rgb(p.sidebar_bg), rgb(p.sidebar_bg_dark));
                check("text", p.sidebar_text, light);
                check("strong text", p.sidebar_text_strong, light);
                check("dark text", p.sidebar_text_dark, dark);
                for (ground, hover, inks) in [
                    (light, p.hover, [p.sidebar_text, p.sidebar_text_strong]),
                    (dark, p.hover_dark, [p.sidebar_text_dark; 2]),
                ] {
                    let hovered = over(hover, ground);
                    for ink in inks {
                        check("hovered", ink, hovered);
                    }
                }
                for dot in [
                    (p.presence, light, p.hover),
                    (p.presence_dark, dark, p.hover_dark),
                ] {
                    let (dot, ground) = (dot.0.map_or(APP_PRESENCE, rgb), over(dot.2, dot.1));
                    assert!(dot.contrast(ground) >= 3.0, "hovered dot: {c:?}");
                }
                for dark in [false, true] {
                    let (rail, frame) = (p.rail_inks(dark), [p.frame, p.frame_dark]);
                    let frame = rgb(frame[usize::from(dark)]);
                    let letter = over(rail.letter_tile, frame);
                    check("rail letter", 0xffffffff, letter);
                    let hovered = over(rail.letter_tile, over(rail.letter_hover, frame));
                    check("hovered rail letter", 0xffffffff, hovered);
                }
                check("rail", 0xffffffff, rgb(p.frame));
                check("dark rail", 0xffffffff, rgb(p.frame_dark));
                let selected = rgb(p.selected_bg);
                check("selected", p.selected_text, selected);
                check("tile", p.selected_text, over(p.selected_tile, selected));
                let selected_dark = rgb(p.selected_bg_dark);
                check(
                    "dark tile",
                    p.selected_text,
                    over(p.selected_tile, selected_dark),
                );
                check("count", p.count_text.unwrap(), rgb(p.count_bg.unwrap()));
                check("badge", p.badge_text, rgb(p.badge_bg));
                check("dark badge", p.badge_text_dark, rgb(p.badge_bg_dark));
            }
        }
    }
}

#[test]
fn picked_colors_are_drawn_exactly() {
    // Colours that hardly show on the sidebar they are on.
    for c in [Rgb(255, 255, 255), Rgb(0, 0, 0), Rgb(0x61, 0x1f, 0x69)] {
        for sidebar_filled in [false, true] {
            let custom = CustomTheme {
                navigation: c,
                selected: Some(c),
                presence: Some(c),
                badge: Some(c),
                sidebar_filled,
            };
            let p = palette(ThemeId::Custom, Some(&custom));
            assert_eq!(p.selected_bg, c.rgba(255));
            assert_eq!(p.count_bg, Some(c.rgba(255)));
            assert_eq!(custom.colors(), [c; 4]);
        }
    }
}

#[test]
fn nothing_picked_resolves_to_what_is_drawn() {
    let preset = CustomTheme::from_preset(ThemeId::Jade);
    let custom = palette(ThemeId::Custom, Some(&preset));
    assert_eq!(custom, palette(ThemeId::Jade, None));
    assert_eq!(
        preset.colors(),
        [
            rgb(palette(ThemeId::Jade, None).frame),
            ACTIVE_BLUE,
            Rgb(0x00, 0x7a, 0x5a),
            Rgb(0xe0, 0x1e, 0x5a),
        ]
    );
    let filled = CustomTheme::from_sidebar_color(Rgb(255, 255, 255));
    assert_eq!(
        filled.colors()[1],
        rgb(sidebar_palette(Rgb(255, 255, 255)).selected_bg)
    );
}

const FOUR: [Rgb; 4] = [
    Rgb(0x61, 0x1f, 0x69),
    Rgb(0x11, 0x64, 0xa3),
    Rgb(0x00, 0x7a, 0x5a),
    Rgb(0xe0, 0x1e, 0x5a),
];
const FOUR_TEXT: &str = "#611F69,#1164A3,#007A5A,#E01E5A";

#[test]
fn theme_string_round_trips() {
    assert_eq!(theme_string(FOUR), FOUR_TEXT);
    let new = SharedTheme {
        colors: FOUR,
        old_form: false,
    };
    for text in [
        FOUR_TEXT,
        "  611f69 1164a3\n007a5a,\t#e01e5a \n",
        "#611F69, #1164A3, #007A5A, #E01E5A,",
    ] {
        assert_eq!(parse_theme(text), Ok(new), "{text}");
    }
    // The sidebar switch stays with the theme in use.
    for filled in [false, true] {
        let current = CustomTheme {
            sidebar_filled: filled,
            ..CustomTheme::from_sidebar_color(Rgb(1, 2, 3))
        };
        let got = CustomTheme::from_shared(&new, Some(&current));
        assert_eq!((got.colors(), got.sidebar_filled), (FOUR, filled));
    }
    assert!(!CustomTheme::from_shared(&new, None).sidebar_filled);
}

#[test]
fn parses_old_eight_and_ten() {
    // Dracula has four, Catppuccin Mocha ten (`slack-themes.md`).
    let ten = "#1E1E2E,#F8F8FA,#CBA6F7,#1E1E2E,#11111B,#CDD6F4,#CBA6F7,#EBA0AC,#1E1E2E,#CDD6F4";
    let want = SharedTheme {
        colors: [
            Rgb(0x1e, 0x1e, 0x2e),
            Rgb(0xcb, 0xa6, 0xf7),
            Rgb(0xcb, 0xa6, 0xf7),
            Rgb(0xeb, 0xa0, 0xac),
        ],
        old_form: true,
    };
    assert_eq!(parse_theme(ten), Ok(want));
    assert_eq!(parse_theme(&ten[..8 * 8 - 1]), Ok(want));
    assert!(CustomTheme::from_shared(&want, None).sidebar_filled);
}

#[test]
fn parse_rejects_with_reason() {
    use ThemeStringError::{BadColor, Empty, WrongCount};
    let long = "#611F69,".repeat(10_000);
    let long_bad = "x".repeat(100_000);
    let table: [(&str, ThemeStringError); 8] = [
        (" \n, ", Empty),
        ("#111111,#222222,#333333", WrongCount(3)),
        ("#111111 #222222 #333333 #444444 #555555", WrongCount(5)),
        (&long[..9 * 8], WrongCount(9)),
        (&long, WrongCount(10_000)),
        // Reported before the count.
        ("#12345", BadColor("#12345".into())),
        (
            "#611F69,ééééééééééééééééééééééééé",
            BadColor("é".repeat(20)),
        ),
        (&long_bad, BadColor("x".repeat(20))),
    ];
    for (text, want) in table {
        assert_eq!(parse_theme(text), Err(want));
    }
    assert_eq!(
        BadColor("#12345".into()).to_string(),
        "\"#12345\" is not a colour. Use six digits, like #611F69."
    );
    assert_eq!(
        WrongCount(5).to_string(),
        "A theme has 4 colours (8 or 10 in the old form), this has 5."
    );
}

#[test]
fn finds_theme_in_text() {
    let four = FOUR_TEXT;
    let eight = format!("{four},{four}");
    let yes = [
        four.to_string(),
        format!("try this: {four}."),
        format!("({four}), nice"),
        four.replace(',', " , "),
        four.to_lowercase(),
        format!("é {four} é"),
        format!("#123456 and {four}"),
    ];
    for text in yes {
        assert_eq!(theme_in_text(&text).map(|s| s.colors), Some(FOUR), "{text}");
    }
    assert!(theme_in_text(&eight).unwrap().old_form);
    assert!(theme_in_text(&format!("{eight},#000000,#000000")).is_some());
    let first = format!("{four} or #000000,#000000,#000000,#000000");
    assert_eq!(theme_in_text(&first).unwrap().colors, FOUR);
    let no = [
        String::new(),
        "#".to_string(),
        "#111111,#222222,#333333".to_string(),
        format!("{four},#000000"),
        format!("{eight},#000000"),
        four.replace('#', ""),
        four.replacen(',', " ", 1),
        four.replacen(',', ",\n", 1),
        format!("x{four}"),
        format!("1{four}"),
        format!("é{four}"),
        format!("{four}a"),
        format!("{four}0"),
        format!("{four}é"),
        format!("{four}#000000"),
        format!("#000000{four}"),
        format!("{four},#FFF"),
        format!("{four} , #11223344"),
        format!("#11223344,{four}"),
        format!("#FFF, {four}"),
    ];
    for text in no {
        assert_eq!(theme_in_text(&text), None, "{text}");
    }
}

#[test]
fn a_ring_reads_on_every_surface_of_every_theme() {
    let mut palettes: Vec<Palette> = every_palette().into_iter().map(|(_, p)| p).collect();
    for c in grid() {
        for sidebar_filled in [false, true] {
            let custom = CustomTheme {
                selected: Some(c),
                sidebar_filled,
                ..CustomTheme::from_sidebar_color(c)
            };
            palettes.push(palette(ThemeId::Custom, Some(&custom)));
        }
    }
    for p in palettes {
        let (light, dark) = (rgb(p.sidebar_bg), rgb(p.sidebar_bg_dark));
        for surface in [
            rgb(p.frame),
            rgb(p.frame_dark),
            light,
            dark,
            over(p.hover, light),
            over(p.hover_dark, dark),
            rgb(p.selected_bg),
            rgb(p.selected_bg_dark),
        ] {
            let ring = ring_on(surface);
            // The hovered fill is a row's: its ring is picked for the sidebar.
            let r = ring.contrast(surface);
            assert!(r >= 3.0, "{surface:?} {r:.2}");
        }
        for (surface, hovered) in [
            (light, over(p.hover, light)),
            (dark, over(p.hover_dark, dark)),
        ] {
            let r = ring_on(surface).contrast(hovered);
            assert!(r >= 3.0, "hovered {surface:?} {r:.2}");
        }
    }
    // White where the surface is dark, dark where it is light.
    assert_eq!(ring_on(Rgb(0x61, 0x1f, 0x69)), Rgb(255, 255, 255));
    assert_eq!(ring_on(Rgb(0xef, 0xe9, 0xf0)), Rgb(0x1d, 0x1c, 0x1d));
}

#[test]
fn text_on_a_sidebar_reads_hovered_too() {
    let red = Rgb(0xd5, 0x1c, 0x55);
    for c in grid() {
        let p = sidebar_palette(c);
        for (ground, hover) in [(p.sidebar_bg, p.hover), (p.sidebar_bg_dark, p.hover_dark)] {
            let grounds = [rgb(ground), over(hover, rgb(ground))];
            let worst = |c: Rgb| c.contrast(grounds[0]).min(c.contrast(grounds[1]));
            let best = worst(Rgb(0, 0, 0)).max(worst(Rgb(255, 255, 255)));
            let drawn = text_on_ground(red, ground, hover);
            assert!(worst(drawn) >= best.min(4.5), "{c:?} {:.2}", worst(drawn));
            if worst(red) >= 4.5 {
                assert_eq!(drawn, red, "{c:?}");
            }
        }
    }
}

#[test]
fn a_custom_dot_is_corrected_for_the_rail_apart_from_the_sidebar() {
    for navigation in grid() {
        for sidebar_filled in [false, true] {
            let custom = CustomTheme {
                sidebar_filled,
                ..CustomTheme::from_sidebar_color(navigation)
            };
            let p = palette(ThemeId::Custom, Some(&custom));
            for (dot, default, bg) in [
                (p.presence, APP_PRESENCE, p.sidebar_bg),
                (p.presence_dark, APP_PRESENCE_DARK, p.sidebar_bg_dark),
                (p.rail_presence, APP_PRESENCE, p.frame),
                (p.rail_presence_dark, APP_PRESENCE_DARK, p.frame_dark),
            ] {
                let drawn = dot.map_or(default, rgb);
                assert!(drawn.contrast(rgb(bg)) >= 3.0, "{custom:?}");
            }
            assert_eq!(custom.presence, None);
        }
    }
}

#[test]
fn a_ring_between_two_grounds_shows_on_both() {
    let white = Rgb(255, 255, 255);
    let blue = Rgb(29, 155, 209);
    // Both reach it: 3:1 on each.
    let ring = ink_between(blue, Rgb(20, 20, 20), white, 3.0);
    assert!(ring.contrast(white) >= 3.0 && ring.contrast(Rgb(20, 20, 20)) >= 3.0);
    // No colour does: it holds on the second and takes what that leaves of the first.
    let side = Rgb(160, 160, 160);
    let ring = ink_between(blue, side, white, 3.0);
    assert!(ring.contrast(white) >= 3.0);
    assert!(ring.contrast(side) > 2.4);
}
