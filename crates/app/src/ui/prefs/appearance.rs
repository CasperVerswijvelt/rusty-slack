//! Preferences > Appearance: light or dark, the zoom, the theme presets and the custom sidebar
//! colour. Which colours a theme has is `slack_core::palette`; this draws the choices, applies
//! a pick at once and saves it.

use super::{FIELD_H, FONT, Prefs, Section, heading, page, rows::radio_row};
use crate::ui::{State, clickable::clickable, icons, theme::*, window};
use rune::{
    Color, El, Icon, Key, KeyEvent, Mods, TextEdit, TextStyle, Tx, col, edit_access_opt, el, icon,
    row, text, text_input,
};
use slack_core::{
    Appearance, CUSTOM_SWATCHES, CustomTheme, PRESETS, Palette, Rgb, Settings, ThemeId,
    effective_theme, palette,
};

pub(super) const SECTION: Section = Section {
    label: "Appearance",
    nav: "prefs-nav-appearance",
    body: "prefs-appearance",
    pane,
};

/// Key of the custom colour field.
const HEX_KEY: &str = "prefs-hex";

const TILE_W: f32 = 108.0;
const TILE_GAP: f32 = 12.0;
const PREVIEW_H: f32 = 56.0;
const PREVIEW_FRAME_W: f32 = 28.0;
const PREVIEW_RADIUS: f32 = 6.0;
const PREVIEW_INSET: f32 = 10.0;
const PREVIEW_LINE_H: f32 = 6.0;
const PREVIEW_LINE_GAP: f32 = 8.0;
const RING: f32 = 2.0;
const SWATCH: f32 = 28.0;
const SWATCH_GAP: f32 = 8.0;
const FIELD_W: f32 = 140.0;
/// The hex field's row: as tall as the saved colour's tile, with or without one, so a first
/// pick moves nothing under the pointer.
const CUSTOM_TOP_H: f32 = 90.0;
/// Wide enough for "200%", so the buttons stay put.
const PERCENT_W: f32 = 48.0;
const GLYPH: f32 = 14.0;
const APPEARANCES: [(Appearance, &str, &str); 3] = [
    (
        Appearance::System,
        "prefs-appearance-system",
        "Follow the system",
    ),
    (Appearance::Light, "prefs-appearance-light", "Light"),
    (Appearance::Dark, "prefs-appearance-dark", "Dark"),
];

impl State {
    /// Light, dark or the system's: applied and saved.
    fn pick_appearance(&mut self, choice: Appearance) {
        self.change_settings(|s: &mut Settings| s.appearance = choice);
        self.apply_color_scheme();
    }

    /// A preset: applied and saved.
    fn pick_theme(&mut self, id: ThemeId) {
        self.change_theme(|c| c.theme = id);
    }

    /// A custom sidebar colour: applied and saved, and shown in the field.
    fn pick_custom(&mut self, c: Rgb) {
        if let Some(p) = &mut self.prefs {
            p.hex = TextEdit::new(c.to_hex());
            p.error = false;
        }
        self.save_custom(c);
    }

    fn save_custom(&mut self, c: Rgb) {
        self.change_theme(|choice| {
            choice.theme = ThemeId::Custom;
            let old = choice.custom;
            choice.custom = Some(CustomTheme {
                navigation: c,
                ..old.unwrap_or(CustomTheme::from_sidebar_color(c))
            });
        });
    }

    /// The field changed: a colour applies, other text shows the error and saves nothing.
    fn prefs_hex_changed(&mut self) {
        let Some(p) = &mut self.prefs else { return };
        match Rgb::from_hex(&p.hex.text) {
            Some(c) => {
                p.error = false;
                self.save_custom(c);
            }
            None => p.error = !p.hex.text.trim().is_empty(),
        }
    }
}

fn pane(s: &State, p: &Prefs, t: &Theme, dark: bool) -> El {
    page(12.0)
        .child(colour_mode(s.settings.appearance, t))
        .child(el().h(8.0))
        .child(heading(t, "Zoom"))
        .child(zoom(&s.settings, t))
        .child(el().h(8.0))
        .child(heading(t, "Themes"))
        // The tiles wrap to the width the section has.
        .child(
            row()
                .w_full()
                .gap(TILE_GAP)
                .flex_wrap()
                .children(PRESETS.iter().map(|&id| tile(s, t, dark, id))),
        )
        .child(el().h(8.0))
        .child(heading(t, "Custom sidebar colour"))
        .child(custom(s, p, t, dark))
}

/// Spaced as the radio groups of Notifications are.
fn colour_mode(current: Appearance, t: &Theme) -> El {
    col()
        .w_full()
        .gap(8.0)
        .child(heading(t, "Colour mode"))
        .children(APPEARANCES.map(|(choice, key, label)| {
            radio_row(
                key,
                label,
                choice == current,
                move |s: &mut State| s.pick_appearance(choice),
                t,
            )
        }))
}

/// Out, the percentage, in and reset: the steps of Cmd - and Cmd +. A button with no step left
/// is disabled.
fn zoom(settings: &Settings, t: &Theme) -> El {
    let percent = text(format!("{}%", settings.zoom_percent))
        .key("prefs-zoom-value")
        .font(TextStyle::new(FONT, 400.0))
        .color(t.text_strong);
    row()
        .w_full()
        .gap(8.0)
        .center_y()
        .child(zoom_button(
            "prefs-zoom-out",
            "Zoom out",
            glyph(&icons::MINUS, t),
            settings.can_zoom_out().then_some(Settings::zoom_out),
            t,
        ))
        .child(row().w(PERCENT_W).center().child(percent))
        .child(zoom_button(
            "prefs-zoom-in",
            "Zoom in",
            glyph(&icons::PLUS, t),
            settings.can_zoom_in().then_some(Settings::zoom_in),
            t,
        ))
        .child(zoom_button(
            "prefs-zoom-reset",
            "Reset zoom",
            text("Reset")
                .font(TextStyle::new(FONT, 400.0))
                .color(t.text_strong),
            settings.can_zoom_reset().then_some(Settings::zoom_reset),
            t,
        ))
}

fn glyph(g: &'static Icon, t: &Theme) -> El {
    icon(g, GLYPH).color(t.toolbar_glyph)
}

fn zoom_button(
    key: &'static str,
    label: &'static str,
    face: El,
    step: Option<fn(&mut Settings)>,
    t: &Theme,
) -> El {
    clickable(
        row()
            .key(key)
            .role("button")
            .label(label)
            .help(label)
            .min_w(FIELD_H)
            .h(FIELD_H)
            .px(8.0)
            .radius(6.0)
            .border(1.0, t.border_strong)
            .center()
            .child(face),
        t.hover_pane,
        step.map(|step| move |s: &mut State, tx: &mut Tx| window::zoom(s, tx, step)),
    )
}

/// A frame strip, then a sidebar with two rows and a selected one: the palette's own colours in
/// this appearance.
fn preview(p: &Palette, dark: bool, w: f32, h: f32) -> El {
    let (frame, sidebar, text) = if dark {
        (p.frame_dark, p.sidebar_bg_dark, p.sidebar_text_dark)
    } else {
        (p.frame, p.sidebar_bg, p.sidebar_text)
    };
    let line = |w: f32, fill: u32| {
        el().w(w)
            .h(PREVIEW_LINE_H)
            .radius(PREVIEW_LINE_H / 2.0)
            .fill(Color::srgba(fill))
    };
    let rows = col()
        .gap(PREVIEW_LINE_GAP)
        .px(PREVIEW_INSET)
        .py(PREVIEW_INSET)
        .child(line(36.0, text))
        .child(line(48.0, p.selected_bg))
        .child(line(28.0, text));
    row()
        .w(w)
        .h(h)
        .radius(PREVIEW_RADIUS)
        .clip_rounded(PREVIEW_RADIUS)
        .child(el().w(PREVIEW_FRAME_W).h_full().fill(Color::srgba(frame)))
        .child(
            col()
                .grow(1.0)
                .h_full()
                .fill(Color::srgba(sidebar))
                .child(rows),
        )
}

fn ring(on: bool, t: &Theme) -> Color {
    if on { t.accent_blue } else { t.popup_ring }
}

/// One theme: a preview and its name.
fn tile(s: &State, t: &Theme, dark: bool, id: ThemeId) -> El {
    let choice = s.theme_choice();
    let p = palette(id, choice.custom.as_ref());
    let on = effective_theme(choice.theme, choice.custom.as_ref()) == id;
    let body = col()
        .key(format!("theme-{}", format!("{id:?}").to_lowercase()))
        .role("button")
        .label(id.name())
        .w(TILE_W)
        .gap(6.0)
        .child(
            col()
                .w_full()
                .radius(PREVIEW_RADIUS + RING)
                .border(RING, ring(on, t))
                .px(RING)
                .py(RING)
                .child(preview(&p, dark, TILE_W - 4.0 * RING, PREVIEW_H)),
        )
        .child(
            text(id.name())
                .font(TextStyle::new(FONT, if on { 700.0 } else { 400.0 }))
                .color(t.text_strong),
        );
    clickable(
        body,
        Color::TRANSPARENT,
        Some(move |s: &mut State| s.pick_theme(id)),
    )
}

/// The hex field beside the saved colour's tile, which picks it again, and the 12 swatches.
fn custom(s: &State, p: &Prefs, t: &Theme, dark: bool) -> El {
    let choice = s.theme_choice();
    let saved_color = choice.custom.map(|c| c.navigation);
    let chosen = saved_color.filter(|_| choice.theme == ThemeId::Custom);
    let edge = if p.error { t.danger } else { t.border_strong };
    let field = text_input(&p.hex, TextStyle::new(FONT + 1.0, 400.0))
        .key(HEX_KEY)
        .grow(1.0)
        .color(t.text_body)
        .placeholder("#4a154b", t.text_tertiary)
        .no_focus_ring()
        .label("Custom sidebar colour")
        .on_edit_opt(edit_access_opt(|s: &mut State| {
            s.prefs.as_mut().map(|p| &mut p.hex)
        }))
        .on_input_change(|s: &mut State, _: &mut Tx| s.prefs_hex_changed())
        .on_key_preview(|s: &mut State, ev: &KeyEvent, _: &mut Tx| {
            if ev.mods == Mods::NONE && ev.key == Key::Escape {
                s.close_prefs();
                return true;
            }
            false
        });
    let input = row()
        .key("prefs-hex-box")
        .w(FIELD_W)
        .h(FIELD_H)
        .px(10.0)
        .radius(6.0)
        .fill(t.pane_bg)
        .border(if p.error { 2.0 } else { 1.0 }, edge)
        .center_y()
        .focus_visible_within_ring(z(0.8), 0.0, t.accent_blue)
        .child(field);
    let swatches = row()
        .w_full()
        .gap(SWATCH_GAP)
        .flex_wrap()
        .children(CUSTOM_SWATCHES.iter().map(|&c| {
            let on = chosen == Some(c);
            clickable(
                col()
                    .key(format!("prefs-swatch-{}", c.to_hex()))
                    .role("button")
                    .label(c.to_hex())
                    .size(SWATCH + 2.0 * RING, SWATCH + 2.0 * RING)
                    .radius(6.0 + RING)
                    .border(RING, ring(on, t))
                    .px(RING)
                    .py(RING)
                    .child(
                        el().size(SWATCH - 2.0 * RING, SWATCH - 2.0 * RING)
                            .radius(6.0)
                            .border(1.0, t.border_strong)
                            .fill(Color::srgba(u32::from_be_bytes([c.0, c.1, c.2, 255]))),
                    ),
                Color::TRANSPARENT,
                Some(move |s: &mut State| s.pick_custom(c)),
            )
        }));
    let mut field = col().grow(1.0).min_w(0.0).gap(10.0).child(input);
    if p.error {
        field = field.child(
            text("Use six hex digits, like #4a154b.")
                .key("prefs-hex-error")
                .font(TextStyle::new(FONT - 1.0, 400.0))
                .color(t.danger)
                .wrap(),
        );
    }
    // Empty without a saved colour: there is nothing to pick.
    let saved = col()
        .w(TILE_W)
        .children(choice.custom.map(|_| tile(s, t, dark, ThemeId::Custom)));
    let top = row()
        .w_full()
        .h(CUSTOM_TOP_H)
        .gap(TILE_GAP)
        .child(field)
        .child(saved);
    col().w_full().gap(10.0).child(top).child(swatches)
}
