//! Theme tokens and geometry in one place. Colours: Slack's default Aubergine theme from
//! `docs/reference/slack-ui.md` ("Default theme: Aubergine"), a light and a dark value each.
//! Geometry: `slack-ui.md` measurements scaled by [`ZOOM_SCALE`].

use rune::Color;

/// The reference shots were downscaled to about 80% when pasted; Slack itself is at its default
/// 100% zoom. So every measured length is divided by 0.8. Set this to `1.0` to build the shots' own size.
pub const ZOOM_SCALE: f32 = 1.0 / 0.8;

/// A measured length from `slack-ui.md` at the build zoom.
pub const fn z(v: f32) -> f32 {
    v * ZOOM_SCALE
}

// Window and columns.
/// "Window and columns", Title bar: y 0 to 32.
pub const TITLE_BAR_H: f32 = z(32.0);
/// "Window and columns", Workspace rail: x 0 to 56.
pub const RAIL_W: f32 = z(56.0);
/// "Window and columns", Sidebar card: 218 wide.
pub const SIDEBAR_W: f32 = z(218.0);
/// "Sidebar resize limits", minimum: 160 at the shots' zoom (200 at 100%).
pub const SIDEBAR_MIN_W: f32 = z(160.0);
/// "Sidebar resize limits", maximum: 320 at the shots' zoom (400 at 100%).
pub const SIDEBAR_MAX_W: f32 = z(320.0);
/// "Window and columns", Frame hairline: 0.5. A hairline stays 0.5 at any zoom.
pub const HAIRLINE: f32 = 0.5;

// Workspace rail.
/// "Workspace rail", Workspace tile: 30 wide.
pub const RAIL_TILE_W: f32 = z(30.0);
/// "Workspace rail", Workspace tile: 29 tall.
pub const RAIL_TILE_H: f32 = z(29.0);
/// "Workspace rail", Workspace tile: radius about 8.
pub const RAIL_TILE_RADIUS: f32 = z(8.0);
/// "Workspace rail", Item pitch: 54.4.
pub const RAIL_ITEM_PITCH: f32 = z(54.4);
/// "Workspace rail", Label: about 9 pt.
pub const RAIL_LABEL_FONT: f32 = z(9.0);

// Sidebar.
/// "Sidebar", Inner margin: 6.5 left and right inside the card.
pub const SIDEBAR_MARGIN: f32 = z(6.5);
/// "Sidebar", Row height: 22.5.
pub const SIDEBAR_ROW_H: f32 = z(22.5);
/// "Sidebar", Selected row: radius about 5.
pub const SIDEBAR_ROW_RADIUS: f32 = z(5.0);
/// "Sidebar", Row text: 12 pt.
pub const SIDEBAR_FONT: f32 = z(12.0);
/// "Sidebar", Section header: the row height plus 8 extra gap above.
pub const SECTION_HEADER_GAP: f32 = z(8.0);
/// "Sidebar", Section header: the same 22.5 row as an item.
pub const SECTION_HEADER_H: f32 = z(22.5);
/// "Sidebar", Workspace header row: centre y 51.5 in a card that starts at y 32.5, so 38 tall
/// down to the search field at y 78 less margin (derived).
pub const WORKSPACE_HEADER_H: f32 = z(38.0);
/// "Sidebar", Workspace header row: name bold, about 14 pt.
pub const WORKSPACE_NAME_FONT: f32 = z(14.0);
/// "Sidebar", Workspace header row: name at x 70, 13.5 after the card edge at 56.5.
pub const WORKSPACE_NAME_INSET: f32 = z(13.5);
/// "Sidebar", Channel row: text at x 101.5, 38.5 after the row start at x 63.
pub const CHANNEL_TEXT_INSET: f32 = z(38.5);

// Message pane.
/// "Message pane, Channel header": y 32.5 to 101.5.
pub const CHANNEL_HEADER_H: f32 = z(69.0);
/// "Message pane, Channel header", Title row: bold, about 14 pt.
pub const CHANNEL_TITLE_FONT: f32 = z(14.0);
/// "Message pane, Channel header", Title row: icon tile at x 289.5, 14.5 after the pane edge.
pub const CHANNEL_TITLE_INSET: f32 = z(14.5);
/// "Message pane, Message list", Left gutter: 12.5.
pub const GUTTER: f32 = z(12.5);
/// "Message pane, Message list", Avatar: 29 x 29.
pub const AVATAR: f32 = z(29.0);
/// "Message pane, Message list", Avatar: corner radius about 6.
pub const AVATAR_RADIUS: f32 = z(6.0);
/// "Message pane, Message list", Avatar to text gap: 6.5.
pub const AVATAR_GAP: f32 = z(6.5);
/// "Message pane, Message list", Body text: about 12.8 pt, so 13.
pub const BODY_FONT: f32 = z(13.0);
/// "Message pane, Message list", Body text: line height 18.
pub const BODY_LINE_H: f32 = z(18.0);
/// "Message pane, Message list", Timestamp: about 10 pt.
pub const TIMESTAMP_FONT: f32 = z(10.0);
/// "Message pane, Message list", Timestamp: 6.5 after the name.
pub const TIMESTAMP_GAP: f32 = z(6.5);
/// "Message pane, Message list", Secondary text: about 10.5 pt.
pub const SECONDARY_FONT: f32 = z(10.5);
/// "Message pane, Message list", Header message: avatar top to next avatar top, 42.5 for one line.
pub const MESSAGE_HEADER_H: f32 = z(42.5);
/// "Message pane, Day separator": in-list row height 40 (derived, unmeasured).
pub const DAY_SEPARATOR_H: f32 = z(40.0);

// Composer ("Composer (channel)", "Composer send button", "Thread reply composer and checkbox row").
/// Margin left and right of the box: 16.
pub const COMPOSER_MARGIN_X: f32 = z(16.0);
/// Margin below the box: 19.5.
pub const COMPOSER_MARGIN_B: f32 = z(19.5);
/// Box corner radius: about 6.
pub const COMPOSER_RADIUS: f32 = z(6.0);
/// Formatting strip height: 31.
pub const COMPOSER_STRIP_H: f32 = z(31.0);
/// Formatting strip glyphs: about 12 wide.
pub const COMPOSER_STRIP_ICON: f32 = z(12.0);
/// Formatting strip glyph pitch: 25, so the gap is the pitch less the glyph.
pub const COMPOSER_STRIP_GAP: f32 = z(25.0 - 12.0);
/// Strip inset from the box edge: first glyph 10.5 in (thread composer, measured).
pub const COMPOSER_INSET: f32 = z(10.5);
/// Input text padding above and below: 6.4 (the sourced 8 at 100% less the build's 0.8).
pub const COMPOSER_INPUT_PAD_Y: f32 = z(6.4);
/// Most lines the input grows to before it scrolls (D17).
pub const COMPOSER_MAX_LINES: usize = 12;
/// Bottom row height, button tile 22.4 plus 4.8 above and 4.8 below (box 94 = 31 + 30.8 + 32).
pub const COMPOSER_BOTTOM_H: f32 = z(32.0);
/// Bottom row button: 22.4 square (28 at 100%).
pub const COMPOSER_BUTTON: f32 = z(22.4);
/// Bottom row button radius: 3.2 (4 at 100%).
pub const COMPOSER_BUTTON_RADIUS: f32 = z(3.2);
/// Bottom row glyphs: 11 wide (send, measured).
pub const COMPOSER_GLYPH: f32 = z(11.0);
/// Gap between bottom row buttons: about 3.2 (tile pitch 25.5 less the 22.4 tile).
pub const COMPOSER_BUTTON_GAP: f32 = z(3.2);
/// Opacity of a pending (sending) message row (derived: Slack dims it by about half).
pub const PENDING_OPACITY: f32 = 0.5;

/// Opacity of a control without a working action. Slack dims a disabled control to 0.67
/// (`.c-tabs__tab--disabled`), the same in light and dark. See `slack-ui.md`, "Disabled controls".
pub const DISABLED_OPACITY: f32 = 0.67;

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
        }

        impl Theme {
            pub fn new(dark: bool) -> Theme {
                Theme { $($name: $tok.color(dark),)* }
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
    divider: Tok { light: 0x5e5d6021, dark: 0x797c814d },
    link: Tok::solid(0x1264a3, 0x2ba5ce),
    /// Focus ring, primary button.
    accent_blue: Tok::solid(0x1264a3, 0x0a77a7),
    /// Error, unread mention red.
    danger: Tok::solid(0xe01e5a, 0xd3305d),
    /// Mention highlight in a message.
    highlight_yellow: Tok::solid(0xfffae0, 0x2f1e00),
    /// Rail and title bar.
    frame: Tok::solid(0x611f69, 0x431349),
    sidebar_bg: Tok::solid(0xefe9f0, 0x211325),
    sidebar_text: Tok::solid(0x5e345e, 0xbda9c3),
    sidebar_text_unread: Tok::solid(0x39063a, 0xf8f8f8),
    sidebar_selected_bg: Tok::solid(0x1164a3, 0x1164a3),
    sidebar_selected_text: Tok::solid(0xffffff, 0xffffff),
    /// White at 25% over `frame`.
    rail_selected_tile: Tok { light: 0xffffff40, dark: 0xffffff40 },
    /// Composer box border: `otl-sec`.
    composer_border: Tok { light: 0x5e5d6073, dark: 0x797c8180 },
    /// Send button fill: F `--TextyTheme-send-bg`, the same in both appearances.
    send_bg: Tok::solid(0x007a5a, 0x007a5a),
    /// Send button glyph.
    send_text: Tok::solid(0xffffff, 0xffffff),
    /// Hover overlay on the send button: #148567 over #007a5a is white at about 8%.
    hover_send: Tok { light: 0xffffff14, dark: 0xffffff14 },
    /// Send glyph while disabled: light F `#1d1c1db3` at 30% (the wrapper dims by 0.67, so the
    /// alpha here is 0.3 / 0.67 of it); dark measured #797c81.
    send_disabled: Tok { light: 0x1d1c1d80, dark: 0x797c81ff },
    /// Rail count, "Unread mentions" pill.
    badge_bg: Tok::solid(0x83388a, 0xcfa1de),
    badge_text: Tok::solid(0xf9edff, 0x200221),
    /// Hover overlay on a sidebar row: A/B `plt-aubergine-hover`.
    hover_sidebar: Tok { light: 0x39063a21, dark: 0xefe1f514 },
    /// Hover overlay on a control in the pane: A/B `base-pry-hover`.
    hover_pane: Tok { light: 0x4544470f, dark: 0xf8f8f814 },
    /// Hover overlay on the primary button: A/B `base-inv-hgl-1-hover`.
    hover_accent: Tok { light: 0x122a5921, dark: 0xd8eef614 },
    /// Hover overlay on a rail item: white at 15% (derived, unpublished).
    hover_rail: Tok { light: 0xffffff26, dark: 0xffffff26 },
}
