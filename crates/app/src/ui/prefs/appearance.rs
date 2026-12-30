//! Preferences > Appearance: light or dark, the zoom, the theme presets and the custom theme
//! (`custom_theme.rs`). Which colours a theme has is `slack_core::palette`; this draws the
//! choices, applies a pick at once and saves it.

use super::{
    FIELD_H, FONT, Prefs, Section, custom_theme, heading, page,
    rows::{radio_group, radio_row, switch_row},
};
use crate::ui::{State, clickable::clickable, font_families, icons, theme::*, window};
use rune::{Color, El, Icon, LiveRegion, TextStyle, Tx, col, el, icon, row, text};
use slack_core::{
    Appearance, PRESETS, Palette, Settings, ThemeId, UiFont, effective_theme, palette, zoom_said,
};

pub(super) const SECTION: Section = Section {
    label: "Appearance",
    nav: "prefs-nav-appearance",
    body: "prefs-appearance",
    pane,
};

const TILE_W: f32 = 108.0;
const TILE_GAP: f32 = 12.0;
const PREVIEW_H: f32 = 56.0;
const PREVIEW_FRAME_W: f32 = 28.0;
const PREVIEW_RADIUS: f32 = 6.0;
const PREVIEW_INSET: f32 = 10.0;
const PREVIEW_LINE_H: f32 = 6.0;
const PREVIEW_LINE_GAP: f32 = 8.0;
const RING: f32 = 2.0;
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
    pub(in crate::ui) fn pick_appearance(&mut self, choice: Appearance) {
        self.change_settings(|s: &mut Settings| s.appearance = choice);
        self.apply_color_scheme();
    }

    /// The app's font or the system's, in every window: applied and saved.
    fn pick_font(&mut self, font: UiFont, tx: &mut Tx) {
        self.change_settings(|s: &mut Settings| s.font = font);
        let (sans, mono) = font_families(font);
        tx.set_font_families(sans, mono);
    }

    /// A preset, or the saved custom theme: applied and saved.
    fn pick_theme(&mut self, id: ThemeId) {
        self.edit_theme(|c| c.theme = id);
    }

    /// One theme for all workspaces, or one each.
    fn toggle_theme_per_workspace(&mut self) {
        let team = self.view.team_id.clone();
        self.change_settings(|s| s.set_theme_per_workspace(!s.theme_per_workspace, &team));
        self.prefs_theme_moved();
    }
}

fn pane(s: &State, p: &Prefs, t: &Theme, dark: bool) -> El {
    page(12.0)
        .child(colour_mode(s.settings.appearance, t))
        .child(el().h(8.0))
        .child(font_choice(s.settings.font, t))
        .child(el().h(8.0))
        .child(heading(t, "Zoom"))
        .child(zoom(&s.settings, t))
        .child(el().h(8.0))
        .child(heading(t, "Themes"))
        .children(
            s.settings
                .offers_theme_per_workspace(s.workspaces.len())
                .then(|| {
                    switch_row(
                        "theme-one-for-all",
                        "Use one theme for all workspaces",
                        !s.settings.theme_per_workspace,
                        Some(|s: &mut State| s.toggle_theme_per_workspace()),
                        None,
                        t,
                    )
                }),
        )
        .children(s.settings.theme_per_workspace.then(|| {
            text(format!("These colours are for {}.", s.view.workspace_name))
                .key("theme-workspace-note")
                .font(TextStyle::new(FONT, 400.0))
                .color(t.text_tertiary)
                .wrap()
                .min_w(0.0)
        }))
        .child(tiles(s, p, t, dark))
        .child(el().h(8.0))
        .child(custom_theme::view(s, p, t))
}

/// The presets, then the saved custom theme and the one it replaced. They wrap to the width the
/// section has.
fn tiles(s: &State, p: &Prefs, t: &Theme, dark: bool) -> El {
    let choice = s.drawn_theme();
    let [custom, replaced] = p.custom.tiles(&choice);
    let shown = effective_theme(choice.theme, choice.custom.as_ref());
    let theme_tile = |id: ThemeId| {
        tile(
            format!("theme-{}", format!("{id:?}").to_lowercase()),
            id.name(),
            &palette(id, choice.custom.as_ref()),
            shown == id,
            t,
            dark,
            move |s: &mut State| s.pick_theme(id),
        )
    };
    let previous = choice.previous.filter(|_| replaced).map(|previous| {
        tile(
            "theme-previous".to_string(),
            "Previous",
            &palette(ThemeId::Custom, Some(&previous)),
            false,
            t,
            dark,
            |s: &mut State| s.edit_theme(|c| c.swap_previous()),
        )
    });
    row()
        .w_full()
        .gap(TILE_GAP)
        .flex_wrap()
        .children(PRESETS.iter().map(|&id| theme_tile(id)))
        .children(custom.then(|| theme_tile(ThemeId::Custom)))
        .children(previous)
}

/// Spaced as the radio groups of Notifications are.
fn colour_mode(current: Appearance, t: &Theme) -> El {
    col()
        .w_full()
        .gap(8.0)
        .child(heading(t, "Colour mode"))
        .child(radio_group(
            "Colour mode",
            APPEARANCES.map(|(choice, key, label)| {
                radio_row(
                    key,
                    label,
                    choice == current,
                    move |s: &mut State| s.pick_appearance(choice),
                    t,
                )
            }),
        ))
}

fn font_choice(current: UiFont, t: &Theme) -> El {
    let choice = |key, label, font: UiFont| {
        let pick = move |s: &mut State, tx: &mut Tx| s.pick_font(font, tx);
        radio_row(key, label, current == font, pick, t)
    };
    col()
        .w_full()
        .gap(8.0)
        .child(heading(t, "Font"))
        .child(radio_group(
            "Font",
            [
                choice("prefs-font-app", "App font (Lato)", UiFont::App),
                choice("prefs-font-system", "System font", UiFont::System),
            ],
        ))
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
            glyph(&icons::MINUS_14, t),
            settings.can_zoom_out().then_some(Settings::zoom_out),
            t,
        ))
        .child(row().w(PERCENT_W).center().child(percent))
        .child(zoom_button(
            "prefs-zoom-in",
            "Zoom in",
            glyph(&icons::PLUS_14, t),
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

impl State {
    /// Says the zoom a button set. A button with no step left is disabled: the one that goes
    /// back takes the focus.
    fn zoomed(&mut self, button: &str, tx: &mut Tx) {
        let set = &self.settings;
        tx.announce(zoom_said(set.zoom_percent), LiveRegion::Polite);
        let other = match button {
            "prefs-zoom-out" if !set.can_zoom_out() => "prefs-zoom-in",
            "prefs-zoom-in" if !set.can_zoom_in() => "prefs-zoom-out",
            "prefs-zoom-reset" => "prefs-zoom-in",
            _ => return,
        };
        if tx.by_keys() {
            tx.focus(other, true);
        }
    }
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
        step.map(|step| {
            move |s: &mut State, tx: &mut Tx| {
                window::zoom(s, tx, step);
                s.zoomed(key, tx);
            }
        }),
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
fn tile(
    key: String,
    name: &'static str,
    p: &Palette,
    on: bool,
    t: &Theme,
    dark: bool,
    action: impl Fn(&mut State) + 'static,
) -> El {
    let body = col()
        .key(key)
        .role("button")
        .label(name)
        .checked(on)
        .w(TILE_W)
        .gap(6.0)
        .child(
            col()
                .w_full()
                .radius(PREVIEW_RADIUS + RING)
                .border(RING, ring(on, t))
                .px(RING)
                .py(RING)
                .child(preview(p, dark, TILE_W - 4.0 * RING, PREVIEW_H)),
        )
        .child(
            text(name)
                .font(TextStyle::new(FONT, if on { 700.0 } else { 400.0 }))
                .color(t.text_strong),
        );
    clickable(body, Color::TRANSPARENT, Some(action)).press_on_return()
}
