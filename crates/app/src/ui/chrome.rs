//! Window chrome, tooltip and composer-margin lengths (`docs/reference/chrome.md`), re-exported
//! by `theme`.

use super::geometry::{NAV_X, TITLE_BAR_H};
use super::theme::{COMPOSER_BOTTOM_H, COMPOSER_PLUS_H, GUTTER, z};
use rune::Titlebar;

/// The title bar a window on `os` asks Rune for. None on macOS, where asking would move the
/// window buttons.
pub fn titlebar(os: &str) -> Option<Titlebar> {
    (os != "macos").then(|| Titlebar::new(TITLE_BAR_H).own_frame(true))
}

/// Where the history buttons start on `os`, with `leading` taken by window buttons on the left.
/// macOS keeps its room in full screen too, where there are no buttons.
pub fn bar_start(os: &str, leading: f32) -> f32 {
    if os == "macos" {
        NAV_X
    } else {
        leading + CHROME_FRAME
    }
}

// Window chrome (`docs/reference/chrome.md`): the sidebar and the message area are one card on the
// frame, with a 1 px border and rounded outer corners; panes inside it are split by 1 px rules.
/// Corner radius of the card where it meets the frame.
pub const CHROME_RADIUS: f32 = 12.0;
/// Border of the card and of the rules between panes and under headers.
pub const CHROME_BORDER: f32 = 1.0;
/// Frame left showing right of and below the card.
pub const CHROME_FRAME: f32 = 4.0;
/// Smallest window in view points (`slack_core::min_window` scales it by the zoom).
pub const MIN_WINDOW: (f32, f32) = slack_core::MIN_WINDOW;
/// Icon buttons: padding between the glyph and the hover box edge.
pub const ICON_BUTTON_PAD: f32 = 7.0;

// Tooltips (`ui/tooltip.rs`).
pub const TOOLTIP_FONT: f32 = 12.0;
pub const TOOLTIP_RADIUS: f32 = 6.0;
pub const TOOLTIP_PAD_X: f32 = 8.0;
pub const TOOLTIP_PAD_Y: f32 = 5.0;
pub const TOOLTIP_GAP: f32 = 6.0;

/// Margin left, right and below the composer box (below, the typing row comes first), in the channel and the thread pane: the
/// message gutter, so the box is as wide as the message column and the three gaps are equal
/// (`docs/reference/chrome.md`, "Composer over the list").
pub const COMPOSER_MARGIN: f32 = GUTTER;
/// How far the message list runs under the top of the composer block (above the box, the
/// notes and the box itself). Nothing is drawn there: the list is clipped at the block's top edge
/// (`composer::under_box`), so no row shows behind a note. The overlap is slack while the composer
/// animates. Less than the shortest box (input row plus bottom row).
pub const COMPOSER_OVERLAP: f32 = 40.0;
/// The notice above the box of a DM: its emoji or icon, and the gap to the words.
pub const DM_NOTICE_GLYPH: f32 = 14.0;
pub const DM_NOTICE_GAP: f32 = 6.0;

/// The format strip's opacity while the composer is not focused (official: the icons draw
/// (83, 87, 90) against (190, 194, 197) focused, on a (33, 37, 40) box: about a third).
pub const COMPOSER_STRIP_MUTED: f32 = 0.32;

/// Last row's hover fill to the composer box: 16 at 100% (`docs/reference/messages.md`).
pub const COMPOSER_LIST_PAD: f32 = 16.0;

// Typing line.
/// 12 at 100% (official, `chrome.md`), regular weight throughout (Casper's choice).
pub const TYPING_FONT: f32 = 12.0;
/// The typing row: one line box of `TYPING_FONT` at Rune's default 1.25 line height, always
/// there under the box, before the `COMPOSER_MARGIN` below it, so the box does not move when a
/// line shows or goes.
pub const TYPING_ROW_H: f32 = TYPING_FONT * 1.25;
/// Top padding (twice the shift) that moves the line down so its cap top to baseline, not the
/// line box, is centred: the caps sit 0.38 above the line box's centre (measured on a snap).
pub const TYPING_CAP_NUDGE: f32 = 0.76;
/// The composer "+" tile's gap to the bottom border, also used as its gap to the left border.
pub const COMPOSER_PLUS_GAP: f32 = (COMPOSER_BOTTOM_H - COMPOSER_PLUS_H) / 2.0;

/// The channel beside an open thread needs this much (its header and composer: the send button
/// and the tabs fit). With less room the thread takes the whole message area instead
/// (`State::thread_full`).
pub const CHANNEL_MIN_W: f32 = z(310.0);
