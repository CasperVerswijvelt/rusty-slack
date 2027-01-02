//! Theme tokens and geometry in one place. Colours: Slack's default Aubergine theme from
//! `docs/reference/slack-ui.md` ("Default theme: Aubergine"), a light and a dark value each.
//! Geometry: `slack-ui.md` measurements scaled by [`ZOOM_SCALE`].

use rune::{Color, El, el};
use slack_core::{
    APP_BADGE, APP_PRESENCE, APP_PRESENCE_DARK, Palette, Rgb, ink_between, ink_on_ground, ring_on,
    text_on_ground,
};

pub use super::chrome::*;
pub use super::geometry::*;

/// The reference shots were downscaled to about 80% when pasted; Slack itself is at its default
/// 100% zoom. So every measured length is divided by 0.8. Set this to `1.0` to build the shots' own size.
pub const ZOOM_SCALE: f32 = 1.0 / 0.8;

/// A measured length from `slack-ui.md` at the build zoom.
pub const fn z(v: f32) -> f32 {
    v * ZOOM_SCALE
}

/// A horizontal [`HAIRLINE`] in `color`, never under one device pixel: a 0.5 pt fill is lost on
/// a 1x screen.
pub fn hairline(color: Color) -> El {
    rune::rule(HAIRLINE, color)
}

/// The room a [`hairline`] takes, in points, at `px_per_pt` device pixels a point: whole device
/// pixels and at least one, as Rune snaps it. A height that counts a hairline adds this.
pub fn hairline_h(px_per_pt: f32) -> f32 {
    (HAIRLINE * px_per_pt).floor().max(1.0) / px_per_pt
}

/// A 1 px rule over the top edge of its parent: a sibling between rows never drew.
pub fn top_rule(key: String, t: &Theme) -> El {
    el().key(key)
        .h(1.0)
        .fill(t.divider)
        .pin(Some(0.0), Some(0.0), Some(0.0), None)
}

/// A `slack-core` colour, opaque.
pub fn opaque(c: Rgb) -> Color {
    Color::srgb(hex(c))
}

const fn hex(c: Rgb) -> u32 {
    u32::from_be_bytes([0, c.0, c.1, c.2])
}

/// An opaque colour as `slack-core` takes it.
fn rgb_of(c: Color) -> Rgb {
    let byte = |v: f32| {
        let v = if v <= 0.003_130_8 {
            v * 12.92
        } else {
            1.055 * v.powf(1.0 / 2.4) - 0.055
        };
        (v * 255.0).round() as u8
    };
    Rgb(byte(c.r), byte(c.g), byte(c.b))
}

/// Width of the keyboard's focus ring.
pub const RING_W: f32 = 3.0;
/// How far the ring of a filled button stands off it, and every outer ring under Increase
/// Contrast.
pub const RING_GAP: f32 = 2.0;

/// A colour as the `0xRRGGBBAA` `slack-core` takes.
fn rgba_of(c: Color) -> u32 {
    let Rgb(r, g, b) = rgb_of(c);
    u32::from_be_bytes([r, g, b, (c.a * 255.0).round() as u8])
}

/// The ring colour on a `0xRRGGBBAA` surface.
fn ring_of(surface: u32) -> Color {
    let [r, g, b, _] = surface.to_be_bytes();
    opaque(ring_on(Rgb(r, g, b)))
}

/// One colour token: its light and dark value as `0xRRGGBBAA`.
#[derive(Clone, Copy)]
struct Tok {
    light: u32,
    dark: u32,
}

impl Tok {
    /// Both values opaque, `0xRRGGBB`.
    const fn solid(light: u32, dark: u32) -> Tok {
        Tok {
            light: light << 8 | 0xff,
            dark: dark << 8 | 0xff,
        }
    }

    fn color(self, dark: bool) -> Color {
        Color::srgba(if dark { self.dark } else { self.light })
    }
}

macro_rules! tokens {
    ($($(#[$doc:meta])* $name:ident: $tok:expr,)*) => {
        /// The colours of one appearance. Build with [`Theme::new`].
        #[derive(Clone, Copy)]
        pub struct Theme {
            $($(#[$doc])* pub $name: Color,)*
            /// A muted sidebar row's `#` and name; its hover brings back the full colour.
            pub muted_opacity: f32,
            /// The second line of a side list's row.
            pub preview_opacity: f32,
            /// Focus rings on the rail and title bar, on the sidebar and on a selected row.
            pub frame_ring: Color,
            pub sidebar_ring: Color,
            pub selected_ring: Color,
            /// Error text on the sidebar, hovered or not.
            pub sidebar_danger: Color,
            /// The cut-out around the presence dot of a selected row.
            pub selected_cut: Color,
            /// The gap between a control and the ring around it.
            pub ring_offset: f32,
            /// The room a dialog keeps from the window's top edge: more where window buttons
            /// lie over the title bar, as they stay on top of its scrim.
            pub dialog_top: f32,
        }

        impl Theme {
            pub fn new(dark: bool) -> Theme {
                let p = slack_core::palette(slack_core::ThemeId::Aubergine, None);
                let mut t = Theme {
                    $($name: $tok.color(dark),)*
                    muted_opacity: p.muted_opacity(dark, false),
                    preview_opacity: 1.0,
                    frame_ring: Color::WHITE,
                    sidebar_ring: Color::WHITE,
                    selected_ring: Color::WHITE,
                    sidebar_danger: Color::WHITE,
                    selected_cut: Color::WHITE,
                    ring_offset: 0.0,
                    dialog_top: 8.0,
                };
                t.set_grounded(dark, &p);
                t
            }
        }
    };
}

tokens! {
    pane_bg: Tok::solid(0xffffff, 0x1a1d21),
    /// Composer fill, cards.
    pane_bg_raised: Tok::solid(0xf8f8f8, 0x212428),
    text_body: Tok::solid(0x1d1c1d, 0xd1d2d3),
    text_strong: Tok::solid(0x1d1c1d, 0xf8f8f8),
    text_secondary: Tok::solid(0x454447, 0xb9babd),
    /// Placeholder, timestamp.
    text_tertiary: Tok::solid(0x5e5d60, 0x9a9b9e),
    /// Highlight of selected message text. Rune's own is white at 20%, invisible in light.
    text_selection: Tok { light: 0x1264a34d, dark: 0x2ba5ce4d },
    divider: Tok { light: 0x5e5d6021, dark: 0x797c814d },
    /// Edge of an image preview, over the image: black at 12%, white at 14% in dark.
    preview_edge: Tok { light: 0x0000001f, dark: 0xffffff24 },
    /// Outline of a secondary button: `otl-pry`.
    border_strong: Tok::solid(0x7c7a7f, 0x797c81),
    link: Tok::solid(0x1264a3, 0x2ba5ce),
    /// The words of a mention chip: `link`, adjusted to read on its fills.
    mention_text: Tok::solid(0x1263a2, 0x66c1df),
    /// Green words on the pane, hovered or selected too ("Joined").
    success_text: Tok::solid(0x007a5a, 0x2eb67d),
    /// A position bar or waveform: what is still to play and what has, 3:1 on the pane and on
    /// tinted rows, and apart from each other.
    track_rest: Tok::solid(0x8a888d, 0x7d8085),
    track_played: Tok::solid(0x1264a3, 0x52c0e6),
    /// A table's header row. Opaque: a tint over a hovered or saved row costs its words contrast.
    table_head: Tok::solid(0xf8f8f8, 0x212428),
    /// Active presence dot: `base-inv-hgl-2` (not the 2019 #2bac76).
    presence_active: Tok::solid(hex(APP_PRESENCE), hex(APP_PRESENCE_DARK)),
    /// Mention of someone else in a message: `link` at 15% (25% in dark).
    mention_tint: Tok { light: 0x1264a326, dark: 0x2ba5ce40 },
    /// A mention chip on a row under the jump tint: the tint's yellow would swallow `mention_tint`.
    /// Opaque, pale blue in light and deep blue in dark, so the words read over the yellow.
    mention_flash: Tok::solid(0xdcecf8, 0x0f3342),
    /// Primary button and other blue fills.
    accent_blue: Tok::solid(0x1264a3, 0x0a77a7),
    /// Focus ring on the pane, popups and modals, and the focused message's bar: 3:1 on hovered
    /// and tinted rows too.
    focus_ring: Tok::solid(0x1264a3, 0x66c1df),
    /// A plain link on a row under the jump tint.
    link_flash: Tok::solid(0x1264a3, 0x9bdaf0),
    /// The tint of a message jumped to: yellow in light, in dark a deep amber no lighter than a
    /// tinted row, so code and error text still read on it.
    row_flash: Tok { light: 0xf2c74428, dark: 0x362a00ff },
    /// "New" divider line and label: F `.p-threads_flexpane__separator_line__unread`, dark
    /// `.p-thread_separator_row_generic--dark`.
    new_marker: Tok::solid(0xe01e5a, 0xe05837),
    /// Error text and marks.
    danger: Tok::solid(0xd51c55, 0xe17190),
    /// Red fills that carry `on_danger`.
    danger_fill: Tok::solid(hex(APP_BADGE), 0xd3305d),
    /// Mention highlight in a message (dark: Slack yellow at about 27% on the pane).
    highlight_yellow: Tok::solid(0xfffae0, 0x4f3d12),
    /// Rail and title bar.
    frame: Tok::solid(0x611f69, 0x431349),
    sidebar_bg: Tok::solid(0xefe9f0, 0x211325),
    sidebar_text: Tok::solid(0x5e345e, 0xbda9c3),
    sidebar_text_unread: Tok::solid(0x39063a, 0xf8f8f8),
    sidebar_selected_bg: Tok::solid(0x1164a3, 0x1268a9),
    /// Text and icons on a selected sidebar row (and whatever else is filled like one).
    sidebar_selected_text: Tok::solid(0xffffff, 0xffffff),
    /// The letter tile on a selected row: an overlay on `sidebar_selected_bg`.
    selected_tile: Tok { light: 0xffffff40, dark: 0xffffff40 },
    /// Count pills in the sidebar, rail and side views.
    count_bg: Tok::solid(hex(APP_BADGE), 0xd3305d),
    count_text: Tok::solid(0xffffff, 0xffffff),
    /// Active presence dot in the sidebar.
    nav_presence: Tok::solid(hex(APP_PRESENCE), hex(APP_PRESENCE_DARK)),
    /// Active presence dot on the rail.
    rail_presence: Tok::solid(hex(APP_PRESENCE), hex(APP_PRESENCE_DARK)),
    /// Text and icons on a red banner.
    on_danger: Tok::solid(0xffffff, 0xffffff),
    /// Text and icons on a blue fill.
    on_accent: Tok::solid(0xffffff, 0xffffff),
    /// The fill of a selected rail item, over `frame`.
    rail_selected_tile: Tok { light: 0xffffff40, dark: 0xffffff40 },
    /// The same behind a letter, and the hover under it.
    rail_letter_tile: Tok { light: 0xffffff40, dark: 0xffffff40 },
    hover_rail_letter: Tok { light: 0xffffff26, dark: 0xffffff26 },
    /// The ring around the active workspace's tile.
    rail_ring: Tok { light: 0xffffff99, dark: 0xffffff99 },
    /// The tile behind the slash of a selected command suggestion, on the blue.
    accent_tile: Tok { light: 0xffffff40, dark: 0xffffff40 },
    /// Composer box border: `otl-sec`.
    composer_border: Tok { light: 0x5e5d60ac, dark: 0x797c81d4 },
    /// Fill behind a formatting strip button whose mark or block is active (derived).
    strip_active: Tok { light: 0x1d1c1d14, dark: 0xf8f8f81f },
    /// Composer box below the strip band: white in light, the same as the band in dark.
    composer_fill: Tok::solid(0xffffff, 0x212428),
    /// Inline code text: F `.c-mrkdwn__code` colour.
    code_text: Tok::solid(0xcc1b52, 0xe8912d),
    /// Inline code fill: `#1d1c1d0a` light, a matching subtle fill dark.
    code_fill: Tok { light: 0x1d1c1d0a, dark: 0xf8f8f80f },
    /// Code block fill in the composer; dark is the "+" tile's grey so it shows on the box.
    code_block_fill: Tok::solid(0xf8f8f8, 0x2e3034),
    /// Quote bar in the composer: `content-sec` in dark.
    quote_bar: Tok::solid(0xdddddd, 0xb9babd),
    /// Send button fill: F `--TextyTheme-send-bg`, the same in both appearances.
    send_bg: Tok::solid(0x007a5a, 0x007a5a),
    /// Send button glyph.
    send_text: Tok::solid(0xffffff, 0xffffff),
    /// Hover overlay on the send button: #148567 over #007a5a is white at about 8%.
    hover_send: Tok { light: 0xffffff14, dark: 0xffffff14 },
    /// The thin divider between the send glyph and the chevron: white at 35% on the green.
    send_divider: Tok { light: 0xffffff59, dark: 0xffffff59 },
    /// Send glyph while disabled: light F `#1d1c1db3` at 30% (the wrapper dims by 0.67, so the
    /// alpha here is 0.3 / 0.67 of it); dark measured #797c81.
    send_disabled: Tok { light: 0x1d1c1d80, dark: 0x797c81ff },
    /// The composer's "+" tile: dark #2e3034 on the #212428 box, light #f2f2f2 on #f8f8f8.
    tile_bg: Tok::solid(0xf2f2f2, 0x2e3034),
    /// Message row under the pointer: F `surf-pry` over the pane.
    row_hover: Tok { light: 0x1d1c1d0f, dark: 0xf8f8f80f },
    /// The same over a saved or pinned row: weaker in light, darkening in dark.
    row_hover_tinted: Tok { light: 0x1d1c1d08, dark: 0x00000033 },
    /// The hover drawn over the jump tint: the tint is opaque in dark, so it darkens. In light a
    /// darkening one costs the words their contrast, so it pales the yellow.
    row_hover_flash: Tok { light: 0xffffff99, dark: 0x00000033 },
    /// The 4 px halo around a focused edit field: `accent_blue` at 30%.
    accent_halo: Tok { light: 0x1264a34d, dark: 0x0a77a74d },
    /// The pale band behind a saved message and its "Saved for later" line. Memory only, not
    /// measured: light a pale yellow, dark Slack yellow at about 10% over the pane.
    saved_row: Tok::solid(0xfef9ec, 0x302e25),
    /// The pale yellow band behind a pinned message (Slack's pinned tint; dark a matching muted
    /// yellow over the pane). Memory only, not measured.
    pinned_row: Tok::solid(0xfef9ed, 0x302d21),
    /// Files view tiles by type (white glyph on them). Derived from the Slack palette.
    file_image: Tok::solid(0x2eb67d, 0x2a9d6e),
    file_pdf: Tok::solid(0xe01e5a, 0xd3305d),
    file_archive: Tok::solid(0xc98a10, 0xb07d12),
    file_code: Tok::solid(0x1264a3, 0x0a77a7),
    /// Message row being edited: F yellow at 20%.
    row_editing: Tok { light: 0xf2c74433, dark: 0xf2c74433 },
    /// Left bar of an attachment card without a colour: `base-ter`.
    card_bar: Tok::solid(0xdddddd, 0x4a4d52),
    /// Hover toolbar and menus: light white, dark the composer's fill.
    popup_bg: Tok::solid(0xffffff, 0x212428),
    /// Ring around the toolbar and menus: light F `#1d1c1d21`, dark the divider.
    popup_ring: Tok { light: 0x1d1c1d21, dark: 0x797c814d },
    tab_underline: Tok::solid(0x611f69, 0xe3ceeb), // Channel header, active tab (dark measured)
    star_on: Tok::solid(0xbb8711, 0xe6be30), // Channel header, starred (dark measured)
    /// Toolbar glyph: F `#616061`, dark derived.
    toolbar_glyph: Tok::solid(0x616061, 0xb9babd),
    /// Secondary line of the schedule modal: `content-pry` at 70% (light #616061), dark derived.
    content_pry_70: Tok::solid(0x616061, 0xb9babd),
    /// Behind a modal: `base-overlay`.
    scrim: Tok { light: 0x1d1c1db3, dark: 0x101214cc },
    /// Drop shadow of the quick switcher: black at 30%.
    modal_shadow: Tok { light: 0x0000004d, dark: 0x0000004d },
    /// Primary button fill: `base-inv-hgl-2`, dark `presence_active`.
    primary_bg: Tok::solid(0x007a5a, 0x177e56),
    /// Disabled primary button fill: light `base-ter`-ish #dddddd, dark a step above the pane.
    primary_disabled_bg: Tok::solid(0xdddddd, 0x35373b),
    /// Toast pill and its text: derived, dark in both appearances like Slack's.
    toast_bg: Tok::solid(0x1d1c1d, 0x2e3034),
    toast_text: Tok::solid(0xffffff, 0xf8f8f8),
    /// Tooltip: a dark label in both appearances (Slack's), a ring in dark so it reads on the pane.
    tooltip_bg: Tok::solid(0x1d1c1d, 0x0b0c0e),
    tooltip_text: Tok::solid(0xffffff, 0xf8f8f8),
    tooltip_key_bg: Tok { light: 0xffffff33, dark: 0xffffff26 },
    tooltip_ring: Tok { light: 0x00000000, dark: 0xf8f8f833 },
    /// Reaction tooltip: `base-inv-pry`, a thin edge in dark, and `content-inv-sec` for "reacted with".
    reaction_tip_bg: Tok::solid(0x1d1c1d, 0x212428),
    reaction_tip_edge: Tok { light: 0x00000000, dark: 0x797c81ff },
    reaction_tip_quiet: Tok::solid(0xcbcccf, 0xb9babd),
    /// The toast's Undo: `link` lightened to read on the dark pill (derived).
    toast_action: Tok::solid(0x36c5f0, 0x36c5f0),
    /// Rail count, "Unread mentions" pill.
    badge_bg: Tok::solid(0x83388a, 0xcfa1de),
    badge_text: Tok::solid(0xf9edff, 0x200221),
    /// Unchecked checkbox: dark measured (thread-dark), light derived.
    checkbox_border: Tok::solid(0x868686, 0x767676),
    checkbox_fill: Tok::solid(0xffffff, 0x3b3b3b),
    /// Reaction pill and add pill fill: `surf-pry`.
    reaction_fill: Tok::solid(0xf2f2f2, 0x272a2e),
    /// Hover ring of a pill: `otl-pry`.
    reaction_hover_ring: Tok::solid(0x7c7a7f, 0x797c81),
    /// Own reaction: fill, ring (the same as the fill in dark: no ring) and count.
    reaction_own_fill: Tok::solid(0xe3f8ff, 0x0a77a7),
    reaction_own_ring: Tok::solid(0x1264a3, 0x0a77a7),
    reaction_own_text: Tok::solid(0x1264a3, 0xf8f8f8),
    /// Add-reaction glyph: `content-pry` light, `content-ter` dark.
    reaction_add_glyph: Tok::solid(0x1d1c1d, 0x9a9b9e),
    /// Hover overlay on a sidebar row: A/B `plt-aubergine-hover`.
    hover_sidebar: Tok { light: 0x39063a21, dark: 0xefe1f514 },
    /// Hover overlay on a control in the pane: A/B `base-pry-hover`.
    hover_pane: Tok { light: 0x4544470f, dark: 0xf8f8f814 },
    /// Hover overlay on the primary button: A/B `base-inv-hgl-1-hover`.
    hover_accent: Tok { light: 0x122a5921, dark: 0xd8eef614 },
    // Under white words the hover darkens in both modes, so they keep 4.5:1.
    hover_on_accent: Tok { light: 0x122a5921, dark: 0x122a5921 },
    /// Hover overlay on a rail item: white at 15% (derived, unpublished).
    hover_rail: Tok { light: 0xffffff26, dark: 0xffffff26 },
    /// Text and icons on the frame: rail and title bar.
    frame_text: Tok::solid(0xffffff, 0xffffff),
    /// The tint over a pane while files are dragged onto it: `accent_blue` at 12% (derived).
    drop_tint: Tok { light: 0x1264a31f, dark: 0x0a77a73d },
    /// A search hit in a result: Slack yellow (`row_editing`'s colour) at 40%, 25% in dark.
    search_hit: Tok { light: 0xf2c74466, dark: 0xf2c74440 },
    /// One of your keywords in a message: the same yellow, a little stronger since the text stays
    /// regular weight (derived).
    keyword_hit: Tok { light: 0xf2c7448c, dark: 0xf2c74459 },
}

impl Theme {
    /// Increase Contrast (phase 10 D8): borders and dividers become opaque greys of at least 3:1
    /// on every pane fill, secondary and tertiary text at least 4.5:1 and still distinct from body
    /// text, and the coloured text and marks further from their grounds. Muted rows are raised in
    /// [`Theme::themed`]. Nothing else moves.
    fn raise_contrast(&mut self, dark: bool) {
        let (border, text2, text3) = if dark {
            (0x8a8d92, 0xc2c3c6, 0xb0b1b4)
        } else {
            (0x6e6c71, 0x333236, 0x4a494c)
        };
        let s = |v: u32| Color::srgb(v);
        for b in [
            &mut self.divider,
            &mut self.composer_border,
            &mut self.border_strong,
            &mut self.popup_ring,
            &mut self.checkbox_border,
            &mut self.reaction_hover_ring,
        ] {
            *b = s(border);
        }
        for t in [
            &mut self.text_secondary,
            &mut self.toolbar_glyph,
            &mut self.content_pry_70,
        ] {
            *t = s(text2);
        }
        self.text_tertiary = s(text3);
        // The ring follows the raised link; a flashing link in dark is already lighter.
        if dark {
            self.focus_ring = s(0x7fcdea);
        } else {
            self.focus_ring = s(0x0d4f85);
            self.link_flash = s(0x0d4f85);
        }
        let coloured = if dark {
            [
                0x7fcdea, 0xa4daec, 0xf0a3b8, 0xf08a70, 0xf2ad5e, 0xe6be30, 0x7fd9b0, 0xa4daec,
            ]
        } else {
            [
                0x0d4f85, 0x0b4a7d, 0xa81543, 0xa81543, 0xa30f3f, 0x8a6308, 0x075e46, 0x0d4f85,
            ]
        };
        for (t, v) in [
            &mut self.link,
            &mut self.mention_text,
            &mut self.danger,
            &mut self.new_marker,
            &mut self.code_text,
            &mut self.star_on,
            &mut self.success_text,
            &mut self.track_played,
        ]
        .into_iter()
        .zip(coloured)
        {
            *t = s(v);
        }
    }

    /// `ink` moved to have `min` on the sidebar, also under `hover`.
    pub fn read_on_sidebar(&self, ink: Color, hover: Color, min: f64) -> Color {
        let (side, hover) = (rgba_of(self.sidebar_bg), rgba_of(hover));
        opaque(ink_on_ground(rgb_of(ink), side, hover, min))
    }

    /// The colours of what is made for the pane and drawn on the sidebar.
    pub fn for_sidebar(&self) -> Theme {
        let on = |ink, min| self.read_on_sidebar(ink, self.hover_sidebar, min);
        Theme {
            text_tertiary: self.sidebar_text,
            text_strong: on(self.text_strong, 4.5),
            hover_pane: self.hover_sidebar,
            focus_ring: on(self.focus_ring, 3.0),
            ..*self
        }
    }

    /// The ring of the split's grips: the sidebar's has the sidebar on one side of it and the
    /// pane on the other.
    pub fn grip_ring(&self) -> Color {
        let [ink, side, pane] = [self.focus_ring, self.sidebar_bg, self.pane_bg].map(rgb_of);
        opaque(ink_between(ink, side, pane, 3.0))
    }

    /// The blue of a mark on the sidebar: an unread dot, a drop line.
    pub fn sidebar_mark(&self) -> Color {
        self.read_on_sidebar(self.accent_blue, self.hover_sidebar, 3.0)
    }

    /// The track and edge of a switch on the sidebar: `fill` moved until it shows there, while
    /// the white knob still shows on it, else `fill` in an edge.
    pub fn switch_on_sidebar(&self, fill: Color) -> (Color, Color) {
        let moved = self.read_on_sidebar(fill, self.hover_sidebar, 3.0);
        if rgb_of(moved).contrast(rgb_of(Color::WHITE)) >= 3.0 {
            (moved, Color::TRANSPARENT)
        } else {
            (fill, self.sidebar_ring)
        }
    }

    /// The colours picked by what a theme puts under them.
    fn set_grounded(&mut self, dark: bool, p: &Palette) {
        let c = Color::srgba;
        let rail = p.rail_inks(dark);
        self.rail_selected_tile = c(rail.tile);
        self.hover_rail = c(rail.hover);
        self.rail_letter_tile = c(rail.letter_tile);
        self.hover_rail_letter = c(rail.letter_hover);
        self.rail_ring = c(rail.ring);
        self.preview_opacity = p.preview_opacity(dark);
        self.selected_tile = c(p.selected_tile);
        let presence = if dark { p.presence_dark } else { p.presence };
        self.nav_presence = presence.map_or(self.nav_presence, c);
        let on_rail = if dark {
            p.rail_presence_dark
        } else {
            p.rail_presence
        };
        self.rail_presence = on_rail.map_or(self.rail_presence, c);
        let (frame, side, selected, hover, dot) = if dark {
            (
                p.frame_dark,
                p.sidebar_bg_dark,
                p.selected_bg_dark,
                p.hover_dark,
                p.presence_dark
                    .unwrap_or(hex(APP_PRESENCE_DARK) << 8 | 0xff),
            )
        } else {
            (
                p.frame,
                p.sidebar_bg,
                p.selected_bg,
                p.hover,
                p.presence.unwrap_or(hex(APP_PRESENCE) << 8 | 0xff),
            )
        };
        self.sidebar_danger = opaque(text_on_ground(rgb_of(self.danger), side, hover));
        self.selected_cut = ring_of(dot);
        self.frame_ring = ring_of(frame);
        self.sidebar_ring = ring_of(side);
        self.selected_ring = ring_of(selected);
    }

    /// `e`, a control on the rail or the title bar, with its ring.
    pub fn on_frame(&self, e: El) -> El {
        e.focus_ring(RING_W, self.ring_offset, self.frame_ring)
    }

    /// `e`, a control on the sidebar with room around it.
    pub fn on_sidebar(&self, e: El) -> El {
        e.focus_ring(RING_W, self.ring_offset, self.sidebar_ring)
    }

    /// `e`, a row of a sidebar list: the ring lies inside it, so the list does not clip it.
    pub fn sidebar_row(&self, e: El, selected: bool) -> El {
        // A selected row's white ring at its edge would only shrink the fill: the blue shows on
        // both sides of it.
        let (inset, ring) = if selected {
            (RING_W + RING_GAP, self.selected_ring)
        } else {
            (RING_W, self.sidebar_ring)
        };
        e.focus_ring(RING_W, -inset, ring)
    }

    /// `e`, a filled button in the pane: the ring stands off it, so both sides read.
    pub fn off_fill(&self, e: El) -> El {
        e.focus_ring(RING_W, RING_GAP, self.focus_ring)
    }

    /// The colours of one appearance with a theme on top: the frame, the sidebar, the rail, the
    /// tab underline, the badges, count pills and the rail and sidebar presence from `p`. Dark
    /// takes its dark values, and its unread text stays as it is. The pane,
    /// links and buttons never change.
    pub fn themed(dark: bool, contrast: bool, p: &Palette) -> Theme {
        let c = |v: u32| Color::srgba(v);
        let mut t = Theme::new(dark);
        if contrast {
            t.raise_contrast(dark);
        }
        t.muted_opacity = p.muted_opacity(dark, contrast);
        t.set_grounded(dark, p);
        t.ring_offset = if contrast { RING_GAP } else { 0.0 };
        t.sidebar_selected_bg = c(if dark {
            p.selected_bg_dark
        } else {
            p.selected_bg
        });
        t.sidebar_selected_text = c(p.selected_text);
        t.count_bg = p.count_bg.map_or(t.count_bg, c);
        t.count_text = p.count_text.map_or(t.count_text, c);
        if dark {
            t.frame = c(p.frame_dark);
            t.sidebar_bg = c(p.sidebar_bg_dark);
            t.sidebar_text = c(p.sidebar_text_dark);
            t.hover_sidebar = c(p.hover_dark);
            t.tab_underline = c(p.underline_dark);
            t.badge_bg = c(p.badge_bg_dark);
            t.badge_text = c(p.badge_text_dark);
            return t;
        }
        t.tab_underline = c(p.underline);
        t.badge_bg = c(p.badge_bg);
        t.badge_text = c(p.badge_text);
        t.frame = c(p.frame);
        t.sidebar_bg = c(p.sidebar_bg);
        t.sidebar_text = c(p.sidebar_text);
        t.sidebar_text_unread = c(p.sidebar_text_strong);
        t.hover_sidebar = c(p.hover);
        t
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use slack_core::{CustomTheme, Rgb, ThemeId, palette};

    /// The default look must not change: Aubergine is what the tokens already say.
    #[test]
    fn aubergine_matches_current_tokens() {
        let p = palette(ThemeId::Aubergine, None);
        for dark in [false, true] {
            let (a, b) = (Theme::themed(dark, false, &p), Theme::new(dark));
            assert_eq!(a.frame, b.frame);
            assert_eq!(a.sidebar_bg, b.sidebar_bg);
            assert_eq!(a.sidebar_text, b.sidebar_text);
            assert_eq!(a.sidebar_text_unread, b.sidebar_text_unread);
            assert_eq!(a.sidebar_selected_bg, b.sidebar_selected_bg);
            assert_eq!(a.sidebar_selected_text, b.sidebar_selected_text);
            assert_eq!(a.hover_sidebar, b.hover_sidebar);
            assert_eq!(a.rail_selected_tile, b.rail_selected_tile);
            assert_eq!(a.hover_rail, b.hover_rail);
            assert_eq!(a.tab_underline, b.tab_underline);
            assert_eq!(a.badge_bg, b.badge_bg);
            assert_eq!(a.badge_text, b.badge_text);
            assert_eq!(a.muted_opacity, b.muted_opacity);
        }
    }

    #[test]
    fn picked_colors_reach_sidebar_and_counts() {
        let custom = CustomTheme {
            navigation: Rgb(0x28, 0x2a, 0x36),
            selected: Some(Rgb(0xf8, 0xf8, 0xfa)),
            presence: Some(Rgb(0x50, 0xfa, 0x7b)),
            badge: Some(Rgb(0xff, 0xee, 0x55)),
            sidebar_filled: false,
        };
        let p = palette(ThemeId::Custom, Some(&custom));
        let srgb = |v| Color::srgb(v);
        for dark in [false, true] {
            let (t, plain) = (Theme::themed(dark, false, &p), Theme::new(dark));
            assert_eq!(t.sidebar_selected_bg, srgb(0xf8f8fa));
            assert_eq!(t.sidebar_selected_text, srgb(0x1d1c1d), "dark={dark}");
            assert_eq!(t.selected_tile, Color::srgba(p.selected_tile));
            assert_eq!(t.count_bg, srgb(0xffee55));
            assert_eq!(t.count_text, srgb(0x1d1c1d));
            // Bright green shows on the dark sidebar, not on the light one.
            if dark {
                assert_eq!(t.nav_presence, srgb(0x50fa7b));
            } else {
                assert_eq!(t.nav_presence, Color::srgba(p.presence.unwrap()));
                assert_ne!(t.nav_presence, srgb(0x50fa7b));
            }
            // The pane's dot, the blue and red fills and the text on them stay.
            assert_eq!(t.presence_active, plain.presence_active);
            assert_eq!(t.danger, plain.danger);
            assert_eq!(t.accent_blue, plain.accent_blue);
            assert_eq!(t.on_danger, plain.on_danger);
            assert_eq!(t.on_accent, plain.on_accent);
            assert_eq!(t.frame_text, plain.frame_text);
        }
    }
}
