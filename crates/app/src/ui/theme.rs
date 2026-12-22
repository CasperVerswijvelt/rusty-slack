//! Theme tokens and geometry in one place. Colours: Slack's default Aubergine theme from
//! `docs/reference/slack-ui.md` ("Default theme: Aubergine"), a light and a dark value each.
//! Geometry: `slack-ui.md` measurements scaled by [`ZOOM_SCALE`].

use rune::{Color, El, el};
use slack_core::Palette;

pub use super::chrome::*;

/// The reference shots were downscaled to about 80% when pasted; Slack itself is at its default
/// 100% zoom. So every measured length is divided by 0.8. Set this to `1.0` to build the shots' own size.
pub const ZOOM_SCALE: f32 = 1.0 / 0.8;

/// A measured length from `slack-ui.md` at the build zoom.
pub const fn z(v: f32) -> f32 {
    v * ZOOM_SCALE
}

/// A 1 px rule over the top edge of its parent: a sibling between rows never drew.
pub fn top_rule(key: String, t: &Theme) -> El {
    el().key(key)
        .h(1.0)
        .fill(t.divider)
        .pin(Some(0.0), Some(0.0), Some(0.0), None)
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
/// Rail glyph box and how far the icon sits above its centred place: its bottom edge is 19 px above
/// the label's cap top (critique, 100% zoom shot pixels; not scaled).
pub const RAIL_ICON: f32 = 18.0;
pub const RAIL_ICON_LIFT: f32 = 6.0;
/// "Workspace rail", Item pitch: 54.4.
pub const RAIL_ITEM_PITCH: f32 = z(54.4);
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
/// The badge of a Home, DMs or Activity item overlaps the icon's top right: its top is 8 px lower than a workspace tile's.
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
/// "Sidebar", First-level icon: glyph at x 70.5, 7.5 after the row start at x 63.
pub const SIDEBAR_ICON_INSET: f32 = z(7.5);
/// "Sidebar", First-level icon: 13 px at 100% zoom (10.5 at the shot zoom), the top group's and
/// the section headers' icons.
pub const SIDEBAR_ICON_SIZE: f32 = 13.0;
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
/// "Sidebar", Workspace header row: compose icon x 250.5 to 263 (12.5, so 15.5 px at 100% zoom),
/// its right edge 5 inside the margin (x 328 at 100%); the settings icon's place is left free.
pub const COMPOSE_ICON_SIZE: f32 = 15.5;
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
/// Body text: 15 at 100% (`docs/reference/chrome.md`, "Message text", measured against the
/// official client: the old 13 at the 80% shots read about a pixel too big).
pub const BODY_FONT: f32 = 15.0;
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
/// "Message pane, Day separator": in-list row height 40 (derived, unmeasured).
pub const DAY_SEPARATOR_H: f32 = z(40.0);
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
/// The channel beside an open thread needs this much (its header and composer: the send button and the tabs fit). With less room
/// the thread takes the whole message area instead (`State::thread_full`).
pub const CHANNEL_MIN_W: f32 = z(310.0);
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
/// The chevron after the paragraph icon.
pub const COMPOSER_STRIP_CHEVRON: f32 = z(8.0);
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
/// Most lines the input grows to before it scrolls (D17).
pub const COMPOSER_MAX_LINES: usize = 12;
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
/// Right edge 13.6 in from the row's right.
pub const TOOLBAR_RIGHT: f32 = z(13.6);
/// Group ring 0.8.
pub const TOOLBAR_RING: f32 = z(0.8);

// Inline edit ("Inline edit field and buttons").
/// Field radius 6.4.
pub const EDIT_RADIUS: f32 = z(6.4);
/// The field replaces the body: 3.2 above it and 6.4 below.
pub const EDIT_MARGIN_TOP: f32 = -z(3.2);
/// The same margin under a row with no header line, where the field has fill above it instead:
/// the row's own top padding (3.15) is the 4 px of fill.
pub const EDIT_MARGIN_TOP_CONTINUATION: f32 = 0.0;
/// Halo around the focused edit field: 3.2 wide, starting outside the 0.8 ring.
pub const EDIT_HALO: f32 = z(3.2);
pub const EDIT_MARGIN_BOTTOM: f32 = z(6.4);
/// Field padding (as the composer input).
pub const EDIT_PAD_X: f32 = z(9.6);
pub const EDIT_PAD_Y: f32 = z(6.4);
/// Cancel and Save: 22.4 tall, at least 44.8 wide, padding 9.6, label 10.4, radius 3.2, gap 6.4.
pub const EDIT_BUTTON_H: f32 = z(22.4);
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
pub const MODAL_BUTTON_H: f32 = z(28.8);
pub const MODAL_BUTTON_MIN_W: f32 = z(64.0);
pub const MODAL_BUTTON_PAD_X: f32 = z(9.6);
pub const MODAL_BUTTON_FONT: f32 = z(12.0);
pub const MODAL_BUTTON_RADIUS: f32 = z(6.4);
pub const MODAL_BUTTON_GAP: f32 = z(9.6);

// Toast (derived: Slack's dark pill near the bottom of the message pane; unmeasured).
pub const TOAST_H: f32 = z(36.0);
pub const TOAST_PAD_X: f32 = z(16.0);
pub const TOAST_FONT: f32 = z(12.0);
pub const TOAST_GAP: f32 = z(14.0);
/// Gap between the pill's bottom and the composer's top.
pub const TOAST_GAP_ABOVE: f32 = 12.0;
/// Distance from the pane's bottom edge when there is no composer.
pub const TOAST_BOTTOM: f32 = z(104.0);

// Reaction pills ("Reaction pill").
/// Pill height 19.5, padding 6.5, emoji 12, count 9.6, gap emoji to count 3.2, gap between pills 3.2.
pub const REACTION_H: f32 = z(19.5);
pub const REACTION_PAD_X: f32 = z(6.5);
pub const REACTION_EMOJI: f32 = z(12.0);
/// Custom emoji image: 22 px in message text and 16 px in a pill at 100% (`z` of the 80% measure).
pub const EMOJI_TEXT_IMAGE: f32 = z(17.6);
pub const EMOJI_PILL_IMAGE: f32 = z(12.8);
pub const REACTION_COUNT_FONT: f32 = z(9.6);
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

// Title bar search field ("Title bar") and its dropdown.
pub const TITLE_SEARCH_X: f32 = z(228.5);
/// The history buttons ("Title bar"): after the window buttons, each a square with its glyph.
pub const NAV_X: f32 = z(84.0);
pub const NAV_BTN: f32 = z(24.0);
pub const NAV_GLYPH: f32 = z(16.0);
/// Recent list width, row height and the gap under the clock button.
pub const RECENT_W: f32 = z(260.0);
pub const RECENT_ROW_H: f32 = z(32.0);
pub const TITLE_SEARCH_W: f32 = z(296.0);
pub const TITLE_SEARCH_H: f32 = z(22.0);
pub const TITLE_SEARCH_TOP: f32 = z(5.0);
/// Derived: the magnifier inside the field, and its inset.
pub const TITLE_SEARCH_ICON: f32 = z(12.0);
pub const TITLE_SEARCH_PAD: f32 = z(8.0);
/// Derived: the dropdown's corner radius (8 in the plan) and its gap under the field.
pub const SEARCH_DROPDOWN_RADIUS: f32 = z(8.0);
pub const SEARCH_DROPDOWN_GAP: f32 = z(4.0);
/// Derived: the gap between the magnifier and the text in the field.
pub const SEARCH_FIELD_GAP: f32 = TITLE_SEARCH_PAD - z(2.0);
/// Derived: a hint row's gap between its parts and its person's avatar tile.
pub const SEARCH_HINT_GAP: f32 = z(8.0);
pub const SEARCH_HINT_AVATAR: f32 = z(16.0);
pub const SEARCH_HINT_AVATAR_RADIUS: f32 = z(3.0);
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

/// Opacity of a pending (sending) message row (derived: Slack dims it by about half).
pub const PENDING_OPACITY: f32 = 0.5;

/// Opacity of a control without a working action. Slack dims a disabled control to 0.67
/// (`.c-tabs__tab--disabled`), the same in light and dark. See `slack-ui.md`, "Disabled controls".
pub const DISABLED_OPACITY: f32 = 0.67;

/// Opacity of a muted conversation's name in the sidebar (text only).
pub const MUTED_OPACITY: f32 = 0.5;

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
    /// Edge of an image preview, over the image: black at 12%, white at 14% in dark.
    preview_edge: Tok { light: 0x0000001f, dark: 0xffffff24 },
    /// Outline of a secondary button: `otl-pry`.
    border_strong: Tok::solid(0x7c7a7f, 0x797c81),
    link: Tok::solid(0x1264a3, 0x2ba5ce),
    /// Active presence dot: `base-inv-hgl-2` (not the 2019 #2bac76).
    presence_active: Tok::solid(0x007a5a, 0x177e56),
    /// Mention of someone else in a message: `link` at 15% (25% in dark).
    mention_tint: Tok { light: 0x1264a326, dark: 0x2ba5ce40 },
    /// A mention chip on a row under the jump tint: the tint's yellow would swallow `mention_tint`.
    mention_flash: Tok { light: 0x1264a340, dark: 0x2ba5ce66 },
    /// Focus ring, primary button.
    accent_blue: Tok::solid(0x1264a3, 0x0a77a7),
    /// "New" divider line and label: F `.p-threads_flexpane__separator_line__unread`, dark
    /// `.p-thread_separator_row_generic--dark`.
    new_marker: Tok::solid(0xe01e5a, 0xde4e2b),
    /// Error, unread mention red.
    danger: Tok::solid(0xe01e5a, 0xd3305d),
    /// Mention highlight in a message (dark: Slack yellow at about 27% on the pane).
    highlight_yellow: Tok::solid(0xfffae0, 0x4f3d12),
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
    /// Fill behind a formatting strip button whose mark or block is active (derived).
    strip_active: Tok { light: 0x1d1c1d14, dark: 0xf8f8f81f },
    /// Composer box below the strip band: white in light, the same as the band in dark.
    composer_fill: Tok::solid(0xffffff, 0x212428),
    /// Inline code text: F `.c-mrkdwn__code` colour.
    code_text: Tok::solid(0xe01e5a, 0xe8912d),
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
    /// Message row being edited: F yellow at 20%. The tint of a message jumped to from a search.
    row_editing: Tok { light: 0xf2c74433, dark: 0xf2c74433 },
    /// Left bar of an attachment card without a colour: `base-ter`.
    card_bar: Tok::solid(0xdddddd, 0x4a4d52),
    /// Hover toolbar and menus: light white, dark the composer's fill.
    popup_bg: Tok::solid(0xffffff, 0x212428),
    /// Ring around the toolbar and menus: light F `#1d1c1d21`, dark the divider.
    popup_ring: Tok { light: 0x1d1c1d21, dark: 0x797c814d },
    tab_underline: Tok::solid(0x611f69, 0xe3ceeb), // Channel header, active tab (dark measured)
    star_on: Tok::solid(0xecb22e, 0xe6be30), // Channel header, starred (dark measured)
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
    /// Hover overlay on a rail item: white at 15% (derived, unpublished).
    hover_rail: Tok { light: 0xffffff26, dark: 0xffffff26 },
    /// Title bar search field at rest: measured (`slack-ui.md`, "Title bar search fill").
    title_search_bg: Tok::solid(0x6e5967, 0x665862),
    /// Its text and magnifier at rest.
    title_search_text: Tok::solid(0xffffff, 0xffffff),
    /// Its placeholder at rest: white at 70% (derived).
    title_search_hint: Tok { light: 0xffffffb3, dark: 0xffffffb3 },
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
    /// on every pane fill, secondary and tertiary text at least 4.5:1 and still distinct from body text. Nothing else moves.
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
    }

    /// The colours of one appearance with a theme preset on top. Light mode takes the frame, the
    /// sidebar and the rail from `p`. Dark mode keeps its dark sidebar: only the frame and the
    /// selected row change.
    pub fn themed(dark: bool, contrast: bool, p: &Palette) -> Theme {
        let c = |v: u32| Color::srgba(v);
        let mut t = Theme::new(dark);
        if contrast {
            t.raise_contrast(dark);
        }
        t.sidebar_selected_bg = c(p.selected_bg);
        if dark {
            t.frame = c(p.frame_dark);
            return t;
        }
        t.frame = c(p.frame);
        t.sidebar_bg = c(p.sidebar_bg);
        t.sidebar_text = c(p.sidebar_text);
        t.sidebar_text_unread = c(p.sidebar_text_strong);
        t.sidebar_selected_text = c(p.selected_text);
        t.hover_sidebar = c(p.hover);
        t.rail_selected_tile = c(p.rail_selected_tile);
        t.hover_rail = c(p.rail_hover);
        t
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use slack_core::{ThemeId, palette};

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
        }
    }
}
