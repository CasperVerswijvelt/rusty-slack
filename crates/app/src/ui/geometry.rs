//! Lengths and opacities of the theme (`docs/reference/slack-ui.md` measurements scaled by
//! `z`), re-exported by `theme`. New length tokens go here; colours stay in `theme.rs`.

use super::chrome::ICON_BUTTON_PAD;
use super::theme::z;
use slack_core::{HourClock, MessageLayout};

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
/// The item pitch without captions: the 35 pt tile and the space between two.
pub const RAIL_ITEM_PITCH_ICONS: f32 = z(36.0);
/// "Workspace rail", Label: about 9 pt.
pub const RAIL_LABEL_FONT: f32 = z(9.0);
/// "Workspace rail", Workspace tile: x 13.5.
pub const RAIL_TILE_X: f32 = z(13.5);
/// "Workspace rail", Workspace tile: first top at y 38.5, below the 32 title bar.
pub const RAIL_TILES_TOP: f32 = z(38.5) - TITLE_BAR_H;
/// Derived: tile pitch 38 (29 tall plus 9). Slack's multi-workspace rail was not measured.
pub const RAIL_TILE_PITCH: f32 = z(38.0);
/// Active tile ring: its distance outside the tile, corner radius and line width.
pub const RAIL_RING_GAP: f32 = z(2.0);
pub const RAIL_RING_RADIUS: f32 = z(10.0);
pub const RAIL_RING_W: f32 = z(1.5);
/// Derived: the unread dot is 8 across, its rail-coloured ring 2 wide outside it.
pub const RAIL_DOT: f32 = z(8.0);
pub const RAIL_DOT_RING: f32 = z(2.0);
/// "Workspace rail", Count badge: 12 wide x 13 tall, 8 pt bold digit.
pub const RAIL_BADGE_W: f32 = z(12.0);
pub const RAIL_BADGE_H: f32 = z(13.0);
pub const RAIL_BADGE_FONT: f32 = z(8.0);
/// Derived: how far the dot and badge reach past the tile's top right corner.
pub const RAIL_BADGE_OUT: f32 = z(4.0);
/// The badge of a Home, DMs or Activity item overlaps the icon's top right: its pin offset from the item tile's top is the measured 6.4 less `RAIL_BADGE_OUT`.
pub const RAIL_ITEM_BADGE_TOP: f32 = z(6.4) - RAIL_BADGE_OUT;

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
/// "Sidebar", First-level icon: glyph at x 70.5, 7.5 after the row start at x 63, less the 1.75 of
/// empty box before the ink.
pub const SIDEBAR_ICON_INSET: f32 = z(7.5) - 1.75;
/// "Sidebar", First-level icon: the ink is 13 px at 100% zoom (10.5 at the shot zoom), so the box
/// is 16.5. The top group's and the section headers' icons.
pub const SIDEBAR_ICON_SIZE: f32 = 16.5;
/// "Sidebar", First-level icon: text at x 89, 26 after the row start (top items, section headers).
pub const TOP_TEXT_INSET: f32 = z(26.0);
/// "Sidebar", Divider rule: x 66 to 265, so 3 in from each side of the rows (derived: 5 above and
/// below).
pub const SIDEBAR_RULE_INSET: f32 = z(3.0);
/// Measured 12.5 px from the last top row at 100% zoom, and 11 px to the next section (which adds
/// its own `SECTION_HEADER_GAP`).
pub const SIDEBAR_RULE_GAP_ABOVE: f32 = 12.5;
pub const SIDEBAR_RULE_GAP_BELOW: f32 = 11.0 - SECTION_HEADER_GAP;
/// "Sidebar", Divider rule: 0.5 thick, drawn as the sidebar text colour at this opacity (derived:
/// the shots' rule #dad4db is that colour at about a quarter).
pub const SIDEBAR_RULE_OPACITY: f32 = 0.25;
/// "Sidebar", Workspace header row: compose icon x 250.5 to 263 (ink 12.5, so 15.5 px at 100%
/// zoom in a box of 20), its right edge 5 inside the margin (x 328 at 100%).
pub const COMPOSE_ICON_SIZE: f32 = 20.0;
/// The square button around it.
pub const COMPOSE_BUTTON: f32 = 29.5;
pub const COMPOSE_PAD_R: f32 = 0.0;
/// "Sidebar", Workspace header row: chevron x 124.5 to 130.5 (6 wide), 4 after the name (derived).
pub const WORKSPACE_CHEVRON_SIZE: f32 = z(10.0);

// Message pane.
/// "Message pane, Channel header": y 32.5 to 101.5.
pub const CHANNEL_HEADER_H: f32 = z(69.0);
/// "Message pane, Channel header", Title row: bold, about 14 pt.
pub const CHANNEL_TITLE_FONT: f32 = z(14.0);
/// "Message pane, Channel header", Title row: icon tile at x 289.5, 14.5 after the pane edge.
pub const CHANNEL_TITLE_INSET: f32 = z(14.5);
/// "Message pane, Message list", Left gutter: 12.5.
pub const GUTTER: f32 = z(12.5);

/// Space under the last ephemeral row, so "Dismiss message" clears the composer.
pub const EPHEMERAL_END_GAP: f32 = z(8.0);
/// Space under the last row of a list with no composer under it.
pub const LIST_BOTTOM_PAD: f32 = z(21.0);
/// "Message pane, Message list", Avatar: 29 x 29.
pub const AVATAR: f32 = z(29.0);
/// "Message pane, Message list", Avatar: corner radius about 6.
pub const AVATAR_RADIUS: f32 = z(6.0);
/// "Message pane, Message list", Avatar to text gap: 6.5.
pub const AVATAR_GAP: f32 = z(6.5);
// Compact rows (D2: the same text, less white space). Derived, unmeasured.
/// The time column: fits "23:59" at `TIMESTAMP_FONT`.
pub const COMPACT_TIME_W_24: f32 = z(28.0);
/// The same for "12:59 PM".
pub const COMPACT_TIME_W_12: f32 = z(44.0);
/// Above and below a message that starts a group, and one that follows it.
pub const COMPACT_PAD_Y: f32 = z(2.4);
pub const COMPACT_FOLLOW_PAD_Y: f32 = z(0.8);
/// The APP badge's and a status emoji's room in the text line.
pub const COMPACT_APP_W: f32 = 30.0;
pub const COMPACT_APP_H: f32 = 15.0;
pub const COMPACT_STATUS: f32 = 16.0;

/// The time column of a compact row.
pub fn compact_time_w(clock: HourClock) -> f32 {
    match clock {
        HourClock::TwentyFour => COMPACT_TIME_W_24,
        HourClock::Twelve => COMPACT_TIME_W_12,
    }
}

/// Where a message's content starts, from the row's left edge.
pub fn content_inset(layout: MessageLayout, clock: HourClock) -> f32 {
    match layout {
        MessageLayout::Clean => GUTTER + AVATAR + AVATAR_GAP,
        MessageLayout::Compact => GUTTER + compact_time_w(clock) + AVATAR_GAP,
    }
}

/// Body text: 15 at 100% (`docs/reference/chrome.md`, "Message text", measured against the
/// official client: the old 13 at the 80% shots read about a pixel too big).
pub const BODY_FONT: f32 = 15.0;
/// The square after a hex colour value.
pub const SWATCH: f32 = 12.0;
pub const SWATCH_GAP: f32 = 3.0;
pub const SWATCH_RADIUS: f32 = 2.0;
/// Body text: line height 25 at 100% (official, same section).
pub const BODY_LINE_H: f32 = 25.0;
/// Header row (`docs/reference/messages.md`): name line height and lift, equal fill padding.
pub const NAME_LINE_H: f32 = 21.0;
pub const NAME_LIFT: f32 = 3.5;
pub const HEADER_PAD_Y: f32 = z(6.5);
/// "Message pane, Message list", Timestamp: about 10 pt.
pub const TIMESTAMP_FONT: f32 = z(10.0);
/// "Message pane, Message list", Timestamp: 6.5 after the name.
pub const TIMESTAMP_GAP: f32 = z(6.5);
/// "Message pane, Message list", Secondary text: about 10.5 pt.
pub const SECONDARY_FONT: f32 = z(10.5);
/// "Message pane, Message list", Header message: avatar top to next avatar top, 42.5 for one line.
pub const MESSAGE_HEADER_H: f32 = z(46.5);
/// "New" divider ("\"New\" divider"): row 19.2 tall with 6.4 above and below; line 0.8 thick;
/// label 9.6 bold, padding 1.6 3.2 3.2, radius 3.2, 6.4 from the pane's right edge.
pub const NEW_DIVIDER_H: f32 = z(19.2);
pub const NEW_DIVIDER_MARGIN: f32 = z(6.4);
pub const NEW_DIVIDER_LINE: f32 = z(0.8);
pub const NEW_DIVIDER_FONT: f32 = z(9.6);
pub const NEW_DIVIDER_PAD_X: f32 = z(3.2);
pub const NEW_DIVIDER_PAD_TOP: f32 = z(1.6);
pub const NEW_DIVIDER_PAD_BOTTOM: f32 = z(3.2);
pub const NEW_DIVIDER_RADIUS: f32 = z(3.2);
pub const NEW_DIVIDER_RIGHT: f32 = z(6.4);
/// Older messages load when the list is within about one screen of its top (D20).
pub const LOAD_OLDER_DISTANCE: f32 = 800.0;
/// A jumped window asks for its next newer page when the list comes this close to its end.
pub const LOAD_NEWER_DISTANCE: f32 = 400.0;

// Thread side pane ("Thread side pane"). Widths are the doc column, so they come out as 400 default,
// 320 minimum and 720 maximum at the 100% build.
pub const THREAD_W: f32 = z(320.0);
pub const THREAD_MIN_W: f32 = z(256.0);
pub const THREAD_MAX_W: f32 = z(576.0);
/// Dragging within this many screen points of the default snaps to it (Slack's `BaseResizer`).
pub const THREAD_SNAP: f32 = 15.0;
/// One arrow key press moves the edge this far (Slack's `BaseResizer`).
pub const THREAD_KEY_STEP: f32 = 10.0;
/// The channel pane keeps at least this much before the thread pane steps aside (derived).
pub const MAIN_MIN_W: f32 = z(256.0);
/// Header: 35.2 tall, padding 12.8, 0.8 rule underneath, "Thread" bold 12, channel label 10.4.
pub const THREAD_HEADER_H: f32 = z(35.2);
pub const THREAD_HEADER_PAD_X: f32 = z(12.8);
pub const THREAD_HEADER_RULE: f32 = z(0.8);
pub const THREAD_TITLE_FONT: f32 = z(12.0);
pub const THREAD_CHANNEL_FONT: f32 = z(10.4);
pub const THREAD_CLOSE_BUTTON: f32 = THREAD_CLOSE_GLYPH + 2.0 * ICON_BUTTON_PAD;
pub const THREAD_CLOSE_GLYPH: f32 = z(12.0);
/// The "N replies" separator row: 19.2 tall, 6.4 above and below, count 10.4, 9.6 gap to the rule.
pub const THREAD_SEPARATOR_H: f32 = z(19.2);
pub const THREAD_SEPARATOR_MARGIN: f32 = z(6.4);
pub const THREAD_SEPARATOR_GAP: f32 = z(9.6);
/// The rule after the count: 1 px.
pub const THREAD_SEPARATOR_RULE: f32 = 1.0;
/// Reply composer margin above the box: 9.6 (the side and bottom margins are `COMPOSER_MARGIN`).
pub const THREAD_COMPOSER_MARGIN_TOP: f32 = z(9.6);
/// "Also send" checkbox row: box 10.5 with radius 2, label 10.5 a gap of 9.5 after it. Row centre
/// 73.3 below the box top and bottom row centre 96.8 in a 113 tall box (thread-dark, measured),
/// which makes the padding 6.25 above and 2.25 below.
pub const CHECKBOX: f32 = z(10.5);
pub const CHECKBOX_RADIUS: f32 = z(2.0);
pub const CHECKBOX_LABEL_FONT: f32 = z(10.5);
pub const CHECKBOX_GAP: f32 = z(9.5);
pub const CHECKBOX_ROW_PAD_TOP: f32 = z(6.25);
pub const CHECKBOX_ROW_PAD_BOTTOM: f32 = z(2.25);

// Composer ("Composer (channel)", "Composer send button", "Thread reply composer and checkbox row").
/// Box corner radius: about 6.
pub const COMPOSER_RADIUS: f32 = z(6.0);
/// Formatting strip height: 31.
pub const COMPOSER_STRIP_H: f32 = z(31.0);
/// Padding inside a composer code block: x, and y above and below (Rune has one value for both).
pub const COMPOSER_CODE_PAD_X: f32 = z(8.0);
pub const COMPOSER_CODE_PAD_Y: f32 = z(4.0);
/// Formatting strip glyphs: 9.5 to 11.5 wide and 11.5 tall as drawn (11.5 x 1.25 = 14.4 px). The
/// strip icons draw 14 of 24 units tall plus the stroke, so the box is 17 (21.25 px).
pub const COMPOSER_STRIP_ICON: f32 = z(17.0);
/// Formatting strip glyph pitch: 25, so the gap is the pitch less the glyph.
pub const COMPOSER_STRIP_GAP: f32 = z(25.0) - COMPOSER_STRIP_ICON;
/// Group separator in the strip: 1 wide, a little shorter than the strip (derived).
pub const COMPOSER_STRIP_SEPARATOR_H: f32 = z(14.0);
/// Strip inset from the box edge: first glyph 10.5 in (thread composer, measured).
pub const COMPOSER_INSET: f32 = z(10.5);
/// The bold glyph's drawn left edge sits this far inside its icon box (4 of 24 units), so the
/// strip starts that much before `COMPOSER_INSET` for the glyph to land on it.
pub const COMPOSER_STRIP_PAD_L: f32 = COMPOSER_INSET - COMPOSER_STRIP_ICON * 4.0 / 24.0;
/// Input text padding above and below: 6.4 (the sourced 8 at 100% less the build's 0.8).
pub const COMPOSER_INPUT_PAD_Y: f32 = z(6.4);
/// Bottom row height, button tile 22.4 plus 4.8 above and 4.8 below (box 94 = 31 + 30.8 + 32).
pub const COMPOSER_BOTTOM_H: f32 = z(32.0);
/// Bottom row button: 22.4 square (28 at 100%).
pub const COMPOSER_BUTTON: f32 = COMPOSER_GLYPH * 1.4 + 2.0 * ICON_BUTTON_PAD;
/// Bottom row button radius: 3.2 (4 at 100%).
/// The send block's chevron half.
pub const COMPOSER_CHEVRON_W: f32 = z(16.0);
pub const COMPOSER_BUTTON_RADIUS: f32 = z(3.2);
/// The "+" tile: 21.5 x 22.5, radius about 6 (thread composer, measured).
pub const COMPOSER_PLUS_W: f32 = z(21.5);
pub const COMPOSER_PLUS_H: f32 = z(22.5);
pub const COMPOSER_PLUS_RADIUS: f32 = z(6.0);
/// Bottom row glyphs: 11 wide (send, measured).
pub const COMPOSER_GLYPH: f32 = z(11.0);
/// Gap between bottom row buttons: about 3.2 (tile pitch 25.5 less the 22.4 tile).
pub const COMPOSER_BUTTON_GAP: f32 = z(3.2);
// Hover toolbar ("Message hover toolbar").
/// Group padding 3.2.
pub const TOOLBAR_PAD: f32 = z(3.2);
/// Group radius 9.6.
pub const TOOLBAR_RADIUS: f32 = z(9.6);
/// Button 25.6 square.
pub const TOOLBAR_BUTTON: f32 = z(25.6);
/// Button radius 6.4 (the 8 at 100% without the visual refresh).
pub const TOOLBAR_BUTTON_RADIUS: f32 = z(6.4);
/// Button glyph 14.4.
pub const TOOLBAR_GLYPH: f32 = z(14.4);
/// Top edge 12.8 above the row's top.
pub const TOOLBAR_TOP: f32 = z(12.8);
/// The same for a row with no header (`c-message--adjacent`): 22.4.
pub const TOOLBAR_TOP_CONTINUATION: f32 = z(22.4);
/// Compact: the group ends just inside a following row's top, clear of its text.
pub const TOOLBAR_RISE: f32 = TOOLBAR_BUTTON + 2.0 * TOOLBAR_PAD - COMPACT_FOLLOW_PAD_Y;
/// Right edge 13.6 in from the row's right.
pub const TOOLBAR_RIGHT: f32 = z(13.6);
/// Group ring 0.8.
pub const TOOLBAR_RING: f32 = z(0.8);

// Inline edit ("Edit box in the message row"): the composer's parts in a box that starts at the
// avatar's top, inside a band.
pub const EDIT_RADIUS: f32 = z(6.4);
/// The band above and below the box (8.4 at 100%).
pub const EDIT_BAND_PAD: f32 = z(6.7);
/// The bottom row's inset: "+" and Aa 5.4 from the left, Save 5.1 from the right.
pub const EDIT_BOTTOM_PAD_L: f32 = z(5.4);
pub const EDIT_BOTTOM_PAD_R: f32 = z(5.1);
/// The field's line (22.5 at 100%) and the gap under it (5.6), as measured.
pub const EDIT_LINE_H: f32 = z(18.0);
pub const EDIT_INPUT_PAD_B: f32 = z(5.6);
/// Cancel and Save: 21.6 tall, at least 44.8 wide, padding 9.6, label 10.4 (Lato Bold "Cancel"
/// is 31 wide, so the button is Slack's 63 px), radius 3.2, gap 6.4.
pub const EDIT_BUTTON_H: f32 = z(21.6);
pub const EDIT_BUTTON_MIN_W: f32 = z(44.8);
pub const EDIT_BUTTON_PAD_X: f32 = z(9.6);
pub const EDIT_BUTTON_FONT: f32 = z(10.4);
pub const EDIT_BUTTON_RADIUS: f32 = z(3.2);
pub const EDIT_BUTTON_GAP: f32 = z(6.4);

// Message menu (derived: a small macOS-style menu next to the More button).
pub const MENU_MIN_W: f32 = z(150.0);
pub const MENU_PAD: f32 = z(5.0);
pub const MENU_RADIUS: f32 = z(6.0);
pub const MENU_ITEM_H: f32 = z(24.0);
/// A menu item's icon and the gap after it (100% zoom pixels, not scaled).
pub const MENU_ICON: f32 = 18.0;
pub const MENU_ICON_GAP: f32 = 10.0;
pub const MENU_ITEM_PAD_X: f32 = z(10.0);
pub const MENU_ITEM_RADIUS: f32 = z(4.0);
pub const MENU_GAP: f32 = z(4.0);
/// The workspace menu: wide enough for "Sign out of <name>" (derived).
pub const WORKSPACE_MENU_MIN_W: f32 = z(220.0);
/// A rail menu's widest: longer names truncate.
pub const RAIL_MENU_MAX_W: f32 = z(280.0);

// Delete confirm ("Delete confirm modal").
pub const MODAL_W: f32 = z(416.0);
/// The link dialog ("Link dialog"): as wide as the stacked edit dialogs (derived).
pub const LINK_DIALOG_W: f32 = 520.0;
pub const MODAL_RADIUS: f32 = z(6.4);
pub const MODAL_PAD_X: f32 = z(22.4);
pub const MODAL_TITLE_TOP: f32 = z(16.0);
pub const MODAL_TITLE_FONT: f32 = z(17.6);
pub const MODAL_BODY_FONT: f32 = z(12.0);
pub const MODAL_BODY_LINE_H: f32 = z(18.0);
pub const MODAL_FOOTER_PAD_Y: f32 = z(19.2);
/// A dialog's one-line text or select field and its text: 44 and 15 (slack-ui.md).
pub const MODAL_FIELD_H: f32 = z(35.2);
pub const MODAL_FIELD_FONT: f32 = z(12.0);
pub const MODAL_BUTTON_H: f32 = z(28.8);
pub const MODAL_BUTTON_MIN_W: f32 = z(64.0);
pub const MODAL_BUTTON_PAD_X: f32 = z(9.6);
pub const MODAL_BUTTON_FONT: f32 = z(12.0);
pub const MODAL_BUTTON_RADIUS: f32 = z(6.4);
pub const MODAL_BUTTON_GAP: f32 = z(9.6);
/// Between the blocks of a form dialog, its title and footer too.
pub const FORM_DIALOG_GAP: f32 = z(12.0);

// Toast (derived: Slack's dark pill near the bottom of the message pane; unmeasured).
pub const TOAST_H: f32 = z(36.0);
pub const TOAST_PAD_X: f32 = z(16.0);
pub const TOAST_FONT: f32 = z(12.0);
pub const TOAST_GAP: f32 = z(14.0);
/// Gap between the pill's bottom and the composer's top.
pub const TOAST_GAP_ABOVE: f32 = 12.0;
/// The most of the pane's width a toast takes, leaving a margin on each side.
pub const TOAST_MAX_FRAC: f32 = 0.9;
/// Distance from the pane's bottom edge when there is no composer.
pub const TOAST_BOTTOM: f32 = z(104.0);
/// A window under `TOAST_LOW_H + TOAST_BOTTOM` holds it lower, down to `TOAST_LOW_BOTTOM`.
pub const TOAST_LOW_H: f32 = 520.0;
pub const TOAST_LOW_BOTTOM: f32 = z(8.0);
/// The toast's distance from the window's bottom while a dialog is open.
pub const TOAST_OVER_DIALOG_BOTTOM: f32 = z(24.0);

// Reaction pills ("Reaction pill").
/// Pill height 19.5, padding 6.5, emoji 12, count 9.6, gap emoji to count 3.2, gap between pills 3.2.
pub const REACTION_H: f32 = z(19.5);
pub const REACTION_PAD_X: f32 = z(6.5);
pub const REACTION_EMOJI: f32 = z(12.0);
/// Custom emoji image: 22 px in message text and 16 px in a pill at 100% (`z` of the 80% measure).
pub const EMOJI_TEXT_IMAGE: f32 = z(17.6);
pub const EMOJI_PILL_IMAGE: f32 = z(12.8);
/// Emoji in a message of nothing else: 32 px at 100% (a guess), as a custom image and as a
/// glyph's font, and their line.
pub const LARGE_EMOJI: f32 = z(25.6);
pub const LARGE_EMOJI_LINE_H: f32 = z(32.0);
pub const REACTION_COUNT_FONT: f32 = z(9.6);
// Reaction tooltip ("Reaction tooltip").
pub const REACTION_TIP_W: f32 = z(160.0);
/// With more than 9 reactions.
pub const REACTION_TIP_WIDE_W: f32 = z(320.0);
pub const REACTION_TIP_PAD_X: f32 = z(9.6);
pub const REACTION_TIP_PAD_Y: f32 = z(6.4);
pub const REACTION_TIP_RADIUS: f32 = z(6.4);
pub const REACTION_TIP_FONT: f32 = z(10.4);
pub const REACTION_TIP_LINE: f32 = z(13.0);
/// Blur of the thin light edge around it.
pub const REACTION_TIP_EDGE: f32 = 1.0;
/// Between the pill and the tooltip; the arrow is a square turned 45 degrees on its bottom edge.
pub const REACTION_TIP_GAP: f32 = z(6.4);
pub const REACTION_TIP_ARROW: f32 = z(7.2);
/// The square the emoji sits in, and the space below it.
pub const REACTION_TIP_TILE: f32 = z(44.8);
pub const REACTION_TIP_TILE_GAP: f32 = z(6.4);
pub const REACTION_TIP_IMAGE: f32 = z(44.8);
/// Font size of a standard emoji: its glyph is larger than the size, about `REACTION_TIP_IMAGE`.
pub const REACTION_TIP_EMOJI: f32 = z(36.0);
pub const REACTION_GAP: f32 = z(3.2);
pub const REACTION_BAR_GAP: f32 = z(3.2);
/// Ring 0.8 (own light, hover).
pub const REACTION_RING: f32 = z(0.8);
/// Space between the body and the pill row (the measured 19.5 from ascender top wins over 6.4):
/// 5.1 puts the pill top 19.5 below the body's ascender top.
pub const REACTION_BAR_TOP: f32 = z(5.1);
/// Add-reaction pill: 26 wide, glyph 16.
pub const REACTION_ADD_W: f32 = z(26.0);
pub const REACTION_ADD_GLYPH: f32 = z(16.0);

// Title bar ("Title bar").
/// The history buttons ("Title bar"): after the window buttons, each a square with its glyph.
pub const NAV_X: f32 = z(84.0);
pub const NAV_BTN: f32 = z(24.0);
pub const NAV_GLYPH: f32 = z(16.0);
/// Recent list width, row height and the gap under the clock button.
pub const RECENT_W: f32 = z(260.0);
pub const RECENT_ROW_H: f32 = z(32.0);
pub const TITLE_SEARCH_W: f32 = z(296.0);
/// Derived: the command glyph in the shortcut hint.
pub const TITLE_SEARCH_ICON: f32 = z(12.0);
/// Derived: the corner radius of the people and channel dropdowns (8 in the plan).
pub const SEARCH_DROPDOWN_RADIUS: f32 = z(8.0);
/// Derived: the results header's gap, the close button and its glyph.
pub const SEARCH_HEADER_GAP: f32 = z(10.0);
pub const SEARCH_CLOSE: f32 = z(28.0);
pub const SEARCH_CLOSE_RADIUS: f32 = z(6.0);
pub const SEARCH_CLOSE_ICON: f32 = z(16.0);
/// Derived: the line under the last result, and the gap in its error and retry parts.
pub const SEARCH_FOOTER_H: f32 = z(40.0);

// Views (Unreads, Threads): group header, count badge and item chrome.
pub const VIEW_GROUP_H: f32 = z(40.0);
pub const VIEW_GROUP_GLYPH: f32 = z(14.0);
pub const VIEW_BADGE_H: f32 = z(16.0);
/// A view header without tabs: 48 px, title centre y 65 (like the thread pane header).
pub const VIEW_HEADER_H: f32 = z(38.4);
/// A group or card title: 15 px bold; the DM tile in it is 16 px.
pub const VIEW_GROUP_FONT: f32 = z(12.0);
pub const VIEW_GROUP_AVATAR: f32 = z(12.8);
pub const VIEW_ITEM_TITLE_H: f32 = z(30.0);
pub const VIEW_MORE_H: f32 = z(36.0);
/// Estimated heights the virtual lists start from.
pub const VIEW_ROW_EST: f32 = z(48.0);
pub const VIEW_ITEM_EST: f32 = z(150.0);
/// Side lists in the sidebar column (DMs, Activity; D21), derived, not measured: a two-line row
/// (name and time, then the preview), its avatar and padding, and the unread dot of an Activity
/// item. The rows share the sidebar card's 6.5 margin.
pub const SIDE_ROW_H: f32 = z(52.0);
/// An Activity item: the headline's rest gets a line of its own.
pub const SIDE_ROW_TALL_H: f32 = z(66.0);
pub const SIDE_ROW_PAD_X: f32 = z(7.0);
pub const SIDE_AVATAR: f32 = z(32.0);
pub const SIDE_AVATAR_RADIUS: f32 = z(7.0);
/// Measured by the critique: 8 px at x 79 to 87, in the row's left inset (not scaled).
pub const SIDE_DOT: f32 = 8.0;
/// Activity's filter tabs, compact to fit the card: their row, padding and underline.
pub const SIDE_TABS_H: f32 = z(30.0);
pub const SIDE_TAB_PAD_X: f32 = z(4.5);
pub const SIDE_TAB_FONT: f32 = z(11.0);
pub const SIDE_TAB_UNDERLINE: f32 = z(2.0);
/// Later items and the Files rows, derived: a Later item's hover action buttons, a Files row's
/// height, icon tile and glyph, and the "Saved for later" line above a message.
pub const LATER_ACTION: f32 = LATER_ACTION_GLYPH + 2.0 * ICON_BUTTON_PAD;
pub const LATER_ACTION_GLYPH: f32 = z(13.0);
/// A button of a Later item's toolbar: the 24 pt minimum. The toolbar ends 30 pt down, below the
/// middle of an item with only a title (about 37 pt); a click under or left of it opens the item.
pub const LATER_ROW_ACTION: f32 = 24.0;
pub const FILE_ROW_H: f32 = z(56.0);
/// A Scheduled row (slack-ui.md "Scheduled messages list"): at least 72 tall, padding 12, and the
/// pane's left edge (the view header's) on the sides.
pub const SCHEDULED_ROW_MIN_H: f32 = z(72.0);
pub const SCHEDULED_ROW_PAD_X: f32 = CHANNEL_TITLE_INSET;
pub const SCHEDULED_ROW_PAD_Y: f32 = z(12.0);
/// The composer note's line: "N scheduled messages · See all".
pub const COMPOSER_NOTE_H: f32 = z(24.0);
pub const FILE_TILE: f32 = z(36.0);
pub const FILE_TILE_RADIUS: f32 = z(6.0);
pub const FILE_GLYPH: f32 = z(18.0);
/// Later item: the author's avatar and the line the preview keeps.
pub const LATER_AVATAR: f32 = 20.0;
pub const LATER_PREVIEW_LINES: usize = 2;
pub const SAVED_LABEL_H: f32 = z(16.0);
pub const SAVED_LABEL_FONT: f32 = z(10.0);
pub const SAVED_LABEL_GLYPH: f32 = z(10.0);
pub const SEARCH_RETRY_PAD_X: f32 = z(8.0);
pub const SEARCH_RETRY_PAD_Y: f32 = z(2.0);
pub const SEARCH_RETRY_RADIUS: f32 = z(4.0);
pub const SEARCH_RETRY_BORDER: f32 = 1.0;
/// Derived: a result row's padding, the gap between its lines, its where-line, and the gap in it.
pub const SEARCH_ROW_PAD_TOP: f32 = z(8.0);
pub const SEARCH_ROW_PAD_BOTTOM: f32 = z(6.0);
pub const SEARCH_ROW_GAP: f32 = z(4.0);
pub const SEARCH_PLACE_H: f32 = z(14.0);
pub const SEARCH_PLACE_GAP: f32 = z(6.0);
/// Derived: a result row's height estimate for the virtual list: the where-line, the author
/// line and about a line and a half of text.
pub const SEARCH_ROW_H: f32 = SEARCH_ROW_PAD_TOP
    + SEARCH_PLACE_H
    + SEARCH_ROW_GAP
    + BODY_LINE_H * 2.5
    + SEARCH_ROW_PAD_BOTTOM;
/// Derived: the corner radius of a search hit's tint.
pub const SEARCH_HIT_RADIUS: f32 = 2.0;

// Emoji picker popover ("Emoji picker popover").
pub const PICKER_W: f32 = z(288.8);
pub const PICKER_H: f32 = z(326.4);
pub const PICKER_RADIUS: f32 = z(4.8);
pub const PICKER_PAD_TOP: f32 = z(11.2);
pub const PICKER_PAD_X: f32 = z(14.0);
pub const PICKER_PAD_BOTTOM: f32 = z(5.6);
pub const PICKER_SEARCH_H: f32 = z(28.8);
pub const PICKER_SEARCH_RADIUS: f32 = z(6.4);
pub const PICKER_SEARCH_FONT: f32 = z(12.0);
pub const PICKER_SEARCH_PAD_X: f32 = z(9.6);
/// The magnifier's left edge sits 19.6 in from the popover, 5.6 in from the field.
pub const PICKER_SEARCH_ICON: f32 = z(12.0);
pub const PICKER_COLUMNS: usize = 9;
pub const PICKER_CELL_W: f32 = z(28.8);
pub const PICKER_CELL_H: f32 = z(25.6);
pub const PICKER_CELL_GAP: f32 = z(0.8);
pub const PICKER_CELL_RADIUS: f32 = z(4.8);
pub const PICKER_EMOJI: f32 = z(16.0);
/// Left padding of the grid: 8.
pub const PICKER_GRID_PAD_L: f32 = z(8.0);
/// Search results drawn: 32 rows of 9. The grid scrolls.
pub const PICKER_LIMIT: usize = 288;
/// Category tab row (derived, not measured): 28.8 tall, icon 14.4, tab 25.6 wide (ten fit the
/// 260.8 inside the 14 inset).
pub const PICKER_TAB_H: f32 = z(28.8);
pub const PICKER_TAB_W: f32 = z(25.6);
pub const PICKER_TAB_ICON: f32 = z(14.4);
/// One grid row: a cell plus the gap below. A section header is a row of the same height, so
/// the virtualized grid has uniform rows and a tab's offset is exact.
pub const PICKER_ROW_H: f32 = PICKER_CELL_H + PICKER_CELL_GAP;
/// Section header (derived): a row tall, 10.4 bold.
pub const PICKER_HEADER_FONT: f32 = z(10.4);
/// Placeholder box of a custom emoji that has not loaded.
pub const PICKER_PLACEHOLDER_RADIUS: f32 = z(3.2);
/// Footer with the hovered name: 48 tall (Slack's 60 at 80%).
pub const PICKER_FOOTER_H: f32 = z(48.0);
/// Footer emoji: 16 (20 at 100%).
pub const PICKER_FOOTER_EMOJI: f32 = z(16.0);

// GIF picker ("GIF picker"): the emoji picker's popover with the Emoji | GIFs row on top.
pub const PICKER_KIND_H: f32 = z(40.0);
pub const PICKER_KIND_FONT: f32 = z(12.0);
pub const PICKER_KIND_ICON: f32 = z(16.0);
pub const PICKER_KIND_GAP: f32 = z(6.4);
pub const GIF_PICKER_PAD: f32 = z(9.6);
pub const GIF_TILE_H: f32 = z(80.0);
pub const GIF_TILE_GAP: f32 = z(9.6);
pub const GIF_TILE_RADIUS: f32 = z(6.4);
pub const GIF_TILE_HOVER_OPACITY: f32 = 0.7;

/// Opacity of a message or file being sent. Slack dims to about half; this is the faintest that
/// keeps all its text readable, the mention chip in light last.
pub const PENDING_OPACITY: f32 = 0.93;

/// Opacity of a control without a working action. Slack dims a disabled control to 0.67
/// (`.c-tabs__tab--disabled`), the same in light and dark. See `slack-ui.md`, "Disabled controls".
pub const DISABLED_OPACITY: f32 = 0.67;

/// What is dragged, in the place it leaves (rusty-slack's own).
pub const DRAG_SOURCE_OPACITY: f32 = 0.4;
/// The line or outline that shows where a drop lands (rusty-slack's own).
pub const DROP_LINE: f32 = 2.0;

// Presence (phase 3 default 10).
/// Sidebar dot: 6 across, no gutter ring (the row's hover tint would show around one).
pub const PRESENCE_DOT: f32 = z(6.0);
/// Quick switcher dot, on its larger avatar.
pub const PRESENCE_DOT_LARGE: f32 = z(8.0);
/// Extra push of a dot out past the avatar corner, so it covers less of the glyph.
pub const DOT_NUDGE: f32 = z(0.8);
/// The hollow "away" ring's stroke.
pub const PRESENCE_AWAY_STROKE: f32 = z(1.5);
/// The rail self avatar: 29 square, its dot 9.
pub const RAIL_SELF_SIZE: f32 = z(29.0);
pub const RAIL_SELF_DOT: f32 = z(9.0);
/// The zzz badge (notifications paused) on the rail's avatar.
pub const RAIL_PAUSED_BADGE: f32 = z(12.0);
/// Space under the rail's self avatar.
pub const RAIL_SELF_BOTTOM: f32 = z(14.0);
/// The DM header's dot.
pub const HEADER_DOT: f32 = z(9.0);

// Controls of app messages (blocks.rs): buttons, selects and overflow menus (mockup 3b).
pub const CONTROL_GAP: f32 = z(6.4);
/// Space above a row of controls.
pub const CONTROL_ROW_GAP: f32 = z(6.4);
pub const CONTROL_BORDER: f32 = z(0.8);
pub const CONTROL_PAD_Y: f32 = z(2.4);
pub const CONTROL_CHEVRON: f32 = z(9.6);
pub const CONTROL_MORE_GLYPH: f32 = z(12.0);
/// Dimmer than [`DISABLED_OPACITY`], so a disabled control reads as off next to a live link.
pub const CONTROL_DISABLED_OPACITY: f32 = 0.5;
/// An app's checkbox or radio, and what centres it on the first line of its label.
pub const APP_CHECKBOX: f32 = z(12.0);
pub const APP_CHECKBOX_TOP: f32 = z(2.4);
/// The popover of an app's date and time pickers.
pub const APP_PICKER_PAD: f32 = z(8.0);
pub const APP_DATE_W: f32 = z(130.0);
pub const APP_TIME_W: f32 = z(84.0);
pub const APP_TIMES_H: f32 = z(208.0);
/// A longer button or select label is cut with an ellipsis.
pub const CONTROL_MAX_W: f32 = z(240.0);
pub const CONTROL_MENU_W: f32 = z(260.0);
pub const CONTROL_MENU_MAX_H: f32 = z(320.0);

// The search results page (search_results.rs): its tab bar. Mockup 3a's own numbers in px, not
// scaled by z() and not measured from Slack.
pub const SEARCH_TABS_H: f32 = 41.0;
pub const SEARCH_TABS_GAP: f32 = 4.0;
/// Between the pane edge and the first tab's own padding.
pub const SEARCH_TABS_PAD_X: f32 = CHANNEL_TITLE_INSET - SEARCH_TAB_PAD + 4.0;
pub const SEARCH_TAB_PAD: f32 = 10.0;
/// Between a tab's name and its count.
pub const SEARCH_TAB_GAP: f32 = 5.0;
pub const SEARCH_TAB_FONT: f32 = 14.5;
pub const SEARCH_TAB_UNDERLINE: f32 = 2.0;
/// Space above the loading placeholders.
pub const SEARCH_LOADING_PAD_TOP: f32 = z(8.0);
// The filter chips and the sort under the tabs (search_controls.rs) and their pickers.
pub const SEARCH_CONTROLS_PAD_Y: f32 = z(6.0);
pub const SEARCH_CHIP_H: f32 = z(21.0);
pub const SEARCH_CHIP_GAP: f32 = z(6.0);
pub const SEARCH_CHIP_PAD_X: f32 = z(9.0);
/// Between a chip's text and its chevron, check or x.
pub const SEARCH_CHIP_ICON_GAP: f32 = z(4.0);
pub const SEARCH_CHIP_ICON: f32 = z(11.0);
pub const SEARCH_CHIP_CLOSE_ICON: f32 = z(8.0);
/// A longer chip value is cut with an ellipsis.
pub const SEARCH_CHIP_TEXT_MAX_W: f32 = z(220.0);
pub const SEARCH_PICKER_W: f32 = z(220.0);
pub const SEARCH_PICKER_LIST_H: f32 = z(230.0);

/// The bookmarks bar, in pixels at 100% (slack-ui.md "Bookmarks bar").
pub const BOOKMARKS_BAR_H: f32 = 44.0;
