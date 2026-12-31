//! The day chip of a message list, as Slack draws it. A day's chip sits on a line between two
//! days and, once it scrolls to the top, stays there until the next day's chip pushes it out:
//! Rune does that as a sticky header (`virtual_sticky_headers`), frame by frame with the scroll.
//!
//! The chip and its line are two elements: the chip is the sticky list row, the line belongs to
//! the first message of the day and ends at a gap the size of the chip. So only the chip stays
//! when its day scrolls up, and the line goes with the messages.
//!
//! Sizes, measured from 2x shots of the official client against its 15 pt message text
//! (`docs/reference/slack-ui.md`, "Day separator"): text 13 pt bold, chip 30.5 tall with a 1 pt
//! border and fully rounded, 16 pt padding either side of the text, 5.3 below the header.

use super::{Pane, State, clickable::clickable, icons, theme::*};
use chrono::NaiveDate;
use rune::{Color, El, TextStyle, Tx, col, el, icon, row, text};

/// The chip's text size.
const FONT: f32 = 13.0;
const CHIP_H: f32 = 30.5;
/// Padding either side of the text, inside the 1 pt border.
const PAD_X: f32 = 16.0;
const BORDER: f32 = 1.0;
/// The list row of the chip: the chip with 2.75 above and below it.
const ROW_H: f32 = 36.0;
/// The room a chip row leaves above and below its pill.
pub(super) const PILL_INSET: f32 = (ROW_H - CHIP_H) / 2.0;
/// Where the stuck row sits below the list's top: puts the chip 5.3 under the header.
const STICK_INSET: f32 = 2.5;
/// The pill's bottom below the list's top while stuck: a revealed row stops this far down.
pub(super) const CLEAR_OF_CHIP: f32 = STICK_INSET + ROW_H - (ROW_H - CHIP_H) / 2.0;
/// The same for the pill's top.
pub(super) const STUCK_PILL_TOP: f32 = CLEAR_OF_CHIP - CHIP_H;
/// No pill is wider: "Wednesday, 30 September 2025" and its chevron.
pub(super) const MAX_PILL_W: f32 = 260.0;
const LINE_GAP: f32 = 8.0;
/// The chevron icon's box. Its stroke spans half the box (6 to 18 of 24), so the glyph is 5 wide
/// with 2.5 of empty box either side.
const CHEVRON: f32 = 10.0;
const CHEVRON_BEARING: f32 = CHEVRON / 4.0;
/// Measured: text to the chevron's glyph 8.4, the glyph to the chip's outer edge 12.9. The icon
/// box brings its own 2.5 either side, so the gap and the padding give that back.
const CHEVRON_GAP: f32 = 8.4 - CHEVRON_BEARING;
const PAD_RIGHT_CHEVRON: f32 = 12.9 - CHEVRON_BEARING;

/// `ghost` draws only the room the chip takes (for the line to end at), no chip.
fn chip(label: &str, t: &Theme, ghost: bool) -> El {
    let c = row()
        .h(CHIP_H)
        .px(PAD_X + BORDER)
        .center_y()
        .radius(CHIP_H / 2.0);
    let ink = if ghost {
        Color::TRANSPARENT
    } else {
        t.text_strong
    };
    let c = if ghost {
        c
    } else {
        c.fill(t.pane_bg).border(BORDER, t.divider)
    };
    // The ghost only keeps room: nothing for a screen reader to read twice.
    let c = if ghost { c.a11y_hidden() } else { c };
    c.child(
        text(label.to_string())
            .font(TextStyle::new(FONT, 700.0))
            .color(ink),
    )
}

/// The pill of a chip that opens the jump menu: the label and a chevron, hover, focus, a name.
fn button(pane: Pane, key: String, day: NaiveDate, label: &str, t: &Theme) -> El {
    let anchor = key.clone();
    let pill = chip(label, t, false)
        .key(key)
        .role("button")
        .label(format!("{label}, jump to a date"))
        .gap(CHEVRON_GAP)
        .pr(PAD_RIGHT_CHEVRON)
        .child(icon(&icons::CHEVRON_DOWN_11, CHEVRON).color(t.text_strong));
    clickable(
        pill,
        t.hover_pane,
        Some(move |s: &mut State| s.open_day_menu(pane, anchor.clone(), day)),
    )
}

/// The key of the sticky row of `day` in `pane`. Named by the day, not by the message that
/// opens it: an older page of the same day would take one chip out of the list and put another
/// in, and the old one's exit held its height while the rows jumped.
pub(super) fn key(pane: Pane, day: NaiveDate) -> String {
    format!("{}day-{day}", pane.prefix())
}

/// Paint order of a chip row among the list's rows: over every message row and its hover
/// toolbar, which reaches up into the chip. Only the chip itself takes the pointer.
const CHIP_ORDER: i16 = super::message_row::HOVERED_ORDER + 1;

/// Reports where the pill of a sticky row is, for the toolbar under it to keep clear.
fn reports(pill: El, pane: Pane) -> El {
    pill.on_layout_tx(move |s: &mut State, r, tx: &mut Tx| s.chip_moved(pane, r, tx))
}

/// A sticky row of `middle` between room that passes the pointer to the messages under it.
fn stuck_row(key: String, middle: El, top: f32) -> El {
    let pass = || el().grow(1.0).inert();
    row()
        .key(key)
        .role("heading")
        .w_full()
        .h(ROW_H)
        .sticky_top(top)
        .paint_order(CHIP_ORDER)
        .child(pass().h_full())
        .child(
            col()
                .h_full()
                .child(pass().w_full())
                .child(middle)
                .child(pass().w_full()),
        )
        .child(pass().h_full())
}

/// The sticky row of a thread's day: only its chip, centred. The chip is opaque, so it takes
/// the pointer: a press on it reaches nothing it hides.
pub(super) fn sticky_row(pane: Pane, key: String, label: &str, t: &Theme) -> El {
    // A drag handler of nothing: a drawn element without a handler lets the press through,
    // and one with `on_press` would be a button.
    let pill = chip(label, t, false)
        .key(format!("pill-{key}"))
        .on_drag(|_: &mut State, _, _| {});
    stuck_row(key, reports(pill, pane), STICK_INSET).label(label)
}

/// The sticky row of a day whose chip opens the jump menu. Only the chip takes the
/// pointer: the room around it, above and below too, is inert and passes to the messages under
/// the row.
pub(super) fn jump_row(
    pane: Pane,
    key: String,
    day: NaiveDate,
    label: &str,
    // What covers the list's top: the stuck chip sits under it.
    cover: f32,
    t: &Theme,
) -> El {
    // A heading of no name of its own: the button's is the day, said once.
    let pill = button(pane, format!("jump-{key}"), day, label, t);
    stuck_row(key, reports(pill, pane), STICK_INSET + cover)
        // An older page moves the chip to the day's new first message: never what holds the view.
        .no_scroll_anchor()
}

/// The line of a day, level with its chip: no height of its own, drawn over the chip's row
/// above the message that opens the day, with a gap where the chip is. `lead` is where the line
/// starts when that is past the gutter; the chip stays in the middle.
pub(super) fn line(label: &str, lead: f32, t: &Theme) -> El {
    let rule = || hairline(t.divider).grow(1.0);
    // Both halves start at no width, so that they grow equal and the gap stays where the stuck
    // chip is. The room before the line is a child: padding would widen its half.
    let (left, right) = if lead > GUTTER {
        let room = el().w(lead - GUTTER);
        let left = row().w(0.0).grow(1.0).center_y().child(room).child(rule());
        (left, rule().w(0.0))
    } else {
        (rule(), rule())
    };
    el().w_full().h(0.0).inert().child(
        row()
            .w_full()
            .h(ROW_H)
            .pin(Some(0.0), Some(-ROW_H), Some(0.0), None)
            .px(GUTTER)
            .gap(LINE_GAP)
            .center_y()
            .child(left)
            .child(chip(label, t, true))
            .child(right),
    )
}
