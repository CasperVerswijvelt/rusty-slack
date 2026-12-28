//! Bookmarks (D14): the bar under the channel header. It draws `ConvView::bookmarks` and exists
//! only while the channel has some; it appears and disappears as a size change over
//! `Motion::MEDIUM`. A chip opens its link in the browser, a folder's chip its menu, and a chip
//! without a link its own menu. A right click, Shift+F10 or the menu key open a chip's own menu
//! (`menus.rs`). Chips that do not fit the pane go behind a "More" chip whose menu lists them.
//! While the source takes an order, chips are dragged along the bar. The forms are the generic
//! form modal (`forms.rs`).

mod forms;
mod menus;

pub(super) use menus::confirm;

use super::{
    Pane, State,
    arrange_drag::{Axis, ListDrag},
    attachments,
    clickable::clickable,
    emoji_picker, icons,
    motion::Motion,
    switcher::{fade_through_slot, instant},
    theme::*,
};
use rune::{El, TextStyle, Tx, el, icon, row, text};
use slack_core::{
    BookmarkCommand, BookmarkIcon, BookmarkKind, BookmarkRow, Command, split_visible,
};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

/// Pixels at 100% (slack-ui.md "Bookmarks bar").
const CHIP_H: f32 = 28.0;
const CHIP_RADIUS: f32 = 6.0;
const CHIP_GAP: f32 = 8.0;
const CHIP_ICON: f32 = 16.0;
const CHIP_FONT: f32 = 13.0;
/// Key of the hairline at the bar's bottom edge.
pub(super) const DIVIDER_KEY: &str = "bookmarks-divider";
const BAR_DIVIDER: f32 = 1.0;
const BAR_PAD_X: f32 = 16.0;
/// Key of the "More" chip.
const MORE_KEY: &str = "bookmark-more";
/// Key of the "+" chip.
const ADD_KEY: &str = "bookmark-add";

/// What layout reported of the bar: its width and each chip's width, kept while a chip is hidden.
#[derive(Default)]
pub(super) struct Measured {
    bar_w: f32,
    /// Bookmark id to (title it was measured with, width).
    chips: HashMap<String, (String, f32)>,
    add_w: f32,
    more_w: f32,
    /// The list the open bookmark menu was built from.
    menu_from: Option<Arc<Vec<BookmarkRow>>>,
    /// The bookmark whose removal is asked about.
    pub(super) confirm: Option<menus::Removal>,
}

impl Measured {
    /// How many of `rows` show. A chip not measured yet counts as zero wide, so everything shows
    /// until layout has reported (then the bar re-splits).
    fn visible(&self, rows: &[BookmarkRow]) -> usize {
        if self.bar_w <= 0.0 {
            return rows.len();
        }
        let widths: Vec<f32> = rows
            .iter()
            .map(|b| match self.chips.get(&b.id) {
                Some((title, w)) if *title == b.title => w + CHIP_GAP,
                _ => 0.0,
            })
            .collect();
        let avail = self.bar_w - 2.0 * BAR_PAD_X - self.add_w;
        split_visible(&widths, avail, self.more_w + CHIP_GAP)
    }
}

/// The bar under the header divider. Opening another channel swaps it at once; the bar of one
/// channel appearing or going changes the size over `MEDIUM`, except over rows already drawn:
/// that wake-up is instant, so they never move (`State::wake_refresh`).
pub(super) fn bar(s: &State, pane: Pane, t: &Theme) -> El {
    let v = s.conv(pane);
    let shown = !v.bookmarks.is_empty() && !s.tabs_folded(pane);
    let content = shown.then(|| ("bookmarks-bar".to_string(), content(s, pane, t)));
    instant(
        format!("bookmarks-{}", v.selected.as_deref().unwrap_or("none")),
        fade_through_slot(content).w_full().min_w(0.0),
    )
    .w_full()
    .min_w(0.0)
}

fn content(s: &State, pane: Pane, t: &Theme) -> El {
    let rows = &s.conv(pane).bookmarks;
    let shown = s.conv_ui(pane).bookmark_bar.visible(rows);
    // The chips sit out of flow in a clipped box: their width never widens the pane.
    let chips = row()
        .absolute(0.0, 0.0)
        .h(BOOKMARKS_BAR_H)
        .px(BAR_PAD_X)
        .gap(CHIP_GAP)
        .center_y()
        .children(rows[..shown].iter().map(|b| chip(s, pane, b, t)))
        .children((shown < rows.len()).then(|| more_chip(pane, t)))
        .child(add_chip(s, pane, t));
    // The hairline sits inside the bar's height, over the chips' box: a sibling under it was lost
    // in the size-animated slot.
    row()
        .w_full()
        .min_w(0.0)
        .h(BOOKMARKS_BAR_H)
        .clip_soft(0.0)
        .on_layout(move |s: &mut State, r: [f32; 4]| s.conv_ui_mut(pane).bookmark_bar.bar_w = r[2])
        .on_focus_within_change(move |s: &mut State, within, _: &mut Tx| {
            s.focus_left_header(pane, within)
        })
        .child(chips)
        .child(el().key(DIVIDER_KEY).h(BAR_DIVIDER).fill(t.divider).pin(
            Some(0.0),
            None,
            Some(0.0),
            Some(0.0),
        ))
}

fn chip_key(id: &str) -> String {
    format!("bookmark-{id}")
}

/// The chips of the open channel as a list to drag along. Its name holds the channel, so no
/// chip lands in another channel's bar.
fn drag_list(pane: Pane, team: &str, channel: &str) -> ListDrag {
    ListDrag {
        axis: Axis::Horizontal,
        name: format!("bookmarks-{team}-{channel}"),
        order: Rc::new(move |s| {
            let rows = s.conv(pane).bookmarks.iter();
            rows.map(|b| b.id.clone()).collect()
        }),
        gap: CHIP_GAP,
        color: |t| t.accent_blue,
        drop: Rc::new(move |s, id, anchor, side| {
            if let Some(channel) = s.conv(pane).selected.clone() {
                s.command(Command::Bookmark(BookmarkCommand::Move {
                    channel,
                    id,
                    anchor,
                    side,
                }));
            }
        }),
    }
}

/// A chip's icon and title.
fn face(s: &State, b: &BookmarkRow, t: &Theme) -> El {
    let lead = match &b.icon {
        Some(BookmarkIcon::Emoji(e)) => row()
            .size(CHIP_ICON, CHIP_ICON)
            .center()
            .child(emoji_picker::glyph(s, e, CHIP_ICON, &b.id, t)),
        _ if b.kind == BookmarkKind::Folder => mark(&icons::FOLDER_16, t),
        // The link mark stands in until the site icon is decoded.
        Some(BookmarkIcon::Image(k)) if s.image(k).is_some() => {
            attachments::image_box(s, k, CHIP_ICON, CHIP_ICON, 3.0, t)
        }
        Some(BookmarkIcon::Image(_)) => mark(&icons::LINK_LINE_14, t),
        None if b.link.is_some() => mark(&icons::LINK_LINE_14, t),
        None => mark(&icons::FILE_14, t),
    };
    row()
        .h(CHIP_H)
        .px(8.0)
        .gap(6.0)
        .radius(CHIP_RADIUS)
        .center_y()
        .child(lead)
        .child(
            text(b.title.clone())
                .font(TextStyle::new(CHIP_FONT, 400.0))
                .color(t.text_body),
        )
}

/// A chip on the bar.
fn chip(s: &State, pane: Pane, b: &BookmarkRow, t: &Theme) -> El {
    let v = s.view_state();
    let (id, title) = (b.id.clone(), b.title.clone());
    let mut e = face(s, b, t)
        .key(chip_key(&b.id))
        .on_layout(move |s: &mut State, r: [f32; 4]| {
            s.conv_ui_mut(pane)
                .bookmark_bar
                .chips
                .insert(id.clone(), (title.clone(), r[2]));
        })
        .role("button")
        .label(b.title.clone());
    if b.kind == BookmarkKind::Folder {
        e = e.has_popup(rune::HasPopup::Menu);
    }
    // A chip whose menu is open keeps its hover fill.
    if s.menu_target() == Some(b.id.as_str()) {
        e = e.fill(t.hover_pane);
    }
    if let Some(moved) = s.arrange.gliding() {
        e = e.frame_motion(Motion::size(Motion::MEDIUM));
        if moved == b.id {
            // Over the ones it passes, which must not show through.
            e = e.raise().fill(t.pane_bg);
        }
    }
    let (press, menu) = (b.id.clone(), b.id.clone());
    let e = clickable(
        e,
        t.hover_pane,
        Some(move |s: &mut State, tx: &mut Tx| {
            s.press_bookmark(pane, &press, chip_key(&press), tx)
        }),
    )
    .on_secondary_press(move |s: &mut State, p, _: &mut Tx| {
        s.open_bookmark_menu(pane, &menu, menus::Anchor::Point(p.x, p.y))
    });
    let order = v.switches.bookmark_order && s.bookmarks_change(pane);
    let channel = s.conv(pane).selected.as_deref().filter(|_| order);
    let Some(channel) = channel else {
        return e;
    };
    let list = drag_list(pane, &v.team_id, channel);
    let dragged = b.id.clone();
    let e = list.source(s, e, &b.id, move |s, t| {
        let rows = &s.conv(pane).bookmarks;
        let b = rows.iter().find(|b| b.id == dragged)?;
        Some(face(s, b, t).fill(t.pane_bg).border(1.0, t.popup_ring))
    });
    list.target(s, e, &b.id, t)
}

fn open_link(url: &str, tx: &mut Tx) {
    let _ = tx.open_url(url);
}

fn mark(glyph: &'static rune::Icon, t: &Theme) -> El {
    row()
        .size(CHIP_ICON, CHIP_ICON)
        .center()
        .child(icon(glyph, CHIP_ICON - 2.0).color(t.text_secondary))
}

/// "More" with a chevron, before the add chip: opens the hidden chips.
fn more_chip(pane: Pane, t: &Theme) -> El {
    clickable(
        row()
            .key(MORE_KEY)
            .role("button")
            .label("More bookmarks")
            .help("More bookmarks")
            .has_popup(rune::HasPopup::Menu)
            .on_layout(move |s: &mut State, r: [f32; 4]| {
                s.conv_ui_mut(pane).bookmark_bar.more_w = r[2]
            })
            .h(CHIP_H)
            .px(8.0)
            .gap(6.0)
            .radius(CHIP_RADIUS)
            .center_y()
            .child(
                text("More")
                    .font(TextStyle::new(CHIP_FONT, 400.0))
                    .color(t.text_secondary),
            )
            .child(icon(&icons::CHEVRON_DOWN_11, CHIP_ICON - 4.0).color(t.text_secondary)),
        t.hover_pane,
        Some(move |s: &mut State, _: &mut Tx| s.open_bookmark_more(pane)),
    )
}

/// "+ Add a bookmark" at the end of the bar: its menu adds a bookmark or a folder.
fn add_chip(s: &State, pane: Pane, t: &Theme) -> El {
    clickable(
        row()
            .key(ADD_KEY)
            .on_layout(move |s: &mut State, r: [f32; 4]| {
                s.conv_ui_mut(pane).bookmark_bar.add_w = r[2]
            })
            .role("button")
            .label("Add a bookmark")
            .help("Add a bookmark")
            .has_popup(rune::HasPopup::Menu)
            .h(CHIP_H)
            .px(8.0)
            .gap(6.0)
            .radius(CHIP_RADIUS)
            .center_y()
            .child(icon(&icons::PLUS_14, CHIP_ICON - 2.0).color(t.text_secondary))
            .child(
                text("Add a bookmark")
                    .font(TextStyle::new(CHIP_FONT, 400.0))
                    .color(t.text_secondary),
            ),
        t.hover_pane,
        (s.bookmarks_change(pane)).then_some(move |s: &mut State| s.open_bookmark_add_menu(pane)),
    )
}
