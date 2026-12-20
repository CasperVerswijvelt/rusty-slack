//! Bookmarks (D14): the bar under the channel header, the header's "Add a bookmark" button and the
//! add form. The bar draws `ViewState::bookmarks` and exists only while the channel has some; it
//! appears and disappears as a size change over `Motion::MEDIUM`. A chip opens its link in the
//! browser (one without a link renders disabled). Chips that do not fit the pane go behind a "More"
//! chip whose menu lists them; the menu closes when the list changes, so it never shows a stale
//! item. The form is the generic form modal with a Link
//! and an optional Name field; core's answer (`ViewState::bookmark_add`) closes it or shows its error.

use super::{
    State, attachments,
    clickable::clickable,
    emoji_picker,
    form_modal::{Spec, Submit},
    icons,
    menu::{Anchor, Item, Menu},
    switcher::{fade_through_slot, instant},
    theme::*,
};
use rune::{El, TextStyle, Tx, el, icon, row, text};
use rune_kit::Placement;
use slack_core::{BookmarkIcon, BookmarkRow, Command, ViewState, split_visible};
use std::collections::HashMap;
use std::sync::Arc;

/// Pixels at 100% (slack-ui.md "Bookmarks bar").
const BAR_H: f32 = 44.0;
const CHIP_H: f32 = 28.0;
const CHIP_RADIUS: f32 = 6.0;
const CHIP_GAP: f32 = 8.0;
const CHIP_ICON: f32 = 16.0;
const CHIP_FONT: f32 = 13.0;
/// Key of the hairline at the bar's bottom edge.
pub(super) const DIVIDER_KEY: &str = "bookmarks-divider";
const BAR_DIVIDER: f32 = 1.0;
const BAR_PAD_X: f32 = 16.0;
const HEADER_BUTTON: f32 = 28.0;
/// Key of the "More" chip and of its menu.
const MORE_KEY: &str = "bookmark-more";
const MORE_MENU_KEY: &str = "bookmark-more-menu";
const MORE_MENU_MAX_H: f32 = 320.0;

/// What layout reported of the bar: its width and each chip's width, kept while a chip is hidden.
#[derive(Default)]
pub(super) struct Measured {
    bar_w: f32,
    /// Bookmark id to (title it was measured with, width).
    chips: HashMap<String, (String, f32)>,
    add_w: f32,
    more_w: f32,
    /// The list the open "More" menu was built from.
    menu_from: Option<Arc<Vec<BookmarkRow>>>,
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

impl State {
    /// Opens the add form for the open channel.
    pub(super) fn open_add_bookmark(&mut self, tx: &mut Tx) {
        let Some(channel) = self.view.selected.clone() else {
            return;
        };
        let spec = Spec {
            title: "Add a bookmark".into(),
            label: "Link".into(),
            placeholder: "https://".into(),
            primary: "Add".into(),
            second: Some(("Name".into(), "Optional".into())),
            ..Spec::default()
        };
        let submit: Submit = Arc::new(move |s, _, link, _| {
            let title = Some(s.form_second()).filter(|t| !t.is_empty());
            s.bookmark_wait = Some(s.view.bookmark_add.as_ref().map_or(0, |b| b.seq));
            s.set_form_busy(true);
            s.command(Command::AddBookmark {
                channel: channel.clone(),
                link,
                title,
            });
        });
        self.open_form(spec, submit, tx);
    }

    /// Opens the "More" menu: the chips the bar hides, each opening as its chip does.
    fn open_bookmark_more(&mut self) {
        let rows = self.view.bookmarks.clone();
        let hidden = &rows[self.bookmark_bar.visible(&rows)..];
        let items = hidden
            .iter()
            .map(|b| {
                let glyph = if b.link.is_some() {
                    &icons::LINK
                } else {
                    &icons::FILES
                };
                let item =
                    Item::new(format!("bookmark-more-{}", b.id), b.title.clone()).icon(glyph);
                match b.link.clone() {
                    Some(url) => item.on(move |_, tx| open_link(&url, tx)),
                    None => item,
                }
            })
            .collect();
        let anchor = Anchor::Element {
            key: MORE_KEY.into(),
            placement: Placement::BottomStart,
            gap: MENU_GAP,
        };
        self.bookmark_bar.menu_from = Some(rows);
        self.open_menu(Menu::new(MORE_MENU_KEY, anchor, items).max_height(MORE_MENU_MAX_H));
    }

    /// The open "More" menu closes when the bookmarks change under it (a gateway event), so it
    /// never lists a chip that is gone or leaves one out.
    pub(super) fn track_bookmark_more(&mut self) {
        let same = self
            .bookmark_bar
            .menu_from
            .as_ref()
            .is_some_and(|from| **from == *self.view.bookmarks);
        if !same {
            self.bookmark_bar.menu_from = None;
            self.close_menu_keyed(MORE_MENU_KEY);
        }
    }

    /// Core answered the form: it closes on success and shows the error otherwise.
    pub(super) fn track_bookmark_add(&mut self) {
        let Some(base) = self.bookmark_wait else {
            return;
        };
        if self.form.is_none() {
            self.bookmark_wait = None;
            return;
        }
        let Some(add) = self.view.bookmark_add.clone().filter(|a| a.seq > base) else {
            return;
        };
        self.bookmark_wait = None;
        match add.error {
            None => self.close_form(),
            Some(error) => {
                self.set_form_busy(false);
                self.set_form_error(Some(error));
            }
        }
    }
}

/// The "Add a bookmark" button of the channel header, so the first bookmark can be added while
/// the bar is hidden.
pub(super) fn header_add_button(v: &ViewState, t: &Theme) -> Option<El> {
    v.selected.as_ref()?;
    Some(clickable(
        row()
            .key("header-add-bookmark")
            .role("button")
            .label("Add a bookmark")
            .size(HEADER_BUTTON, HEADER_BUTTON)
            .radius(MODAL_BUTTON_RADIUS)
            .center()
            .child(icon(&icons::PLUS, CHIP_ICON).color(t.toolbar_glyph)),
        t.hover_pane,
        Some(|s: &mut State, tx: &mut Tx| s.open_add_bookmark(tx)),
    ))
}

/// The bar under the header divider. Opening another channel swaps it at once; the bar of one
/// channel appearing or going changes the size over `MEDIUM`.
pub(super) fn bar(s: &State, t: &Theme) -> El {
    let v = s.view_state();
    let content = (!v.bookmarks.is_empty()).then(|| ("bookmarks-bar".to_string(), content(s, t)));
    instant(
        format!("bookmarks-{}", v.selected.as_deref().unwrap_or("none")),
        fade_through_slot(content).w_full().min_w(0.0),
    )
    .w_full()
    .min_w(0.0)
}

fn content(s: &State, t: &Theme) -> El {
    let rows = &s.view_state().bookmarks;
    let shown = s.bookmark_bar.visible(rows);
    // The chips sit out of flow in a clipped box: their width never widens the pane.
    let chips = row()
        .absolute(0.0, 0.0)
        .h(BAR_H)
        .px(BAR_PAD_X)
        .gap(CHIP_GAP)
        .center_y()
        .children(rows[..shown].iter().map(|b| chip(s, b, t)))
        .children((shown < rows.len()).then(|| more_chip(t)))
        .child(add_chip(t));
    // The hairline sits inside the bar's height, over the chips' box: a sibling under it was lost
    // in the size-animated slot.
    row()
        .w_full()
        .min_w(0.0)
        .h(BAR_H)
        .clip_soft(0.0)
        .on_layout(|s: &mut State, r: [f32; 4]| s.bookmark_bar.bar_w = r[2])
        .child(chips)
        .child(el().key(DIVIDER_KEY).h(BAR_DIVIDER).fill(t.divider).pin(
            Some(0.0),
            None,
            Some(0.0),
            Some(0.0),
        ))
}

/// A chip: its icon (emoji, site icon, else a link mark) and title.
fn chip(s: &State, b: &BookmarkRow, t: &Theme) -> El {
    let lead = match &b.icon {
        Some(BookmarkIcon::Emoji(e)) => Some(
            row()
                .size(CHIP_ICON, CHIP_ICON)
                .center()
                .child(emoji_picker::glyph(s, e, CHIP_ICON, &b.id, t)),
        ),
        // The link mark stands in until the site icon is decoded.
        Some(BookmarkIcon::Image(k)) if s.image(k).is_some() => {
            Some(attachments::image_box(s, k, CHIP_ICON, CHIP_ICON, 3.0, t))
        }
        Some(BookmarkIcon::Image(_)) => Some(mark(&icons::LINK, t)),
        None if b.link.is_some() => Some(mark(&icons::LINK, t)),
        // No link: a file mark, the chip stays disabled.
        None => Some(mark(&icons::FILES, t)),
    };
    let action = b
        .link
        .clone()
        .map(|url| move |_: &mut State, tx: &mut Tx| open_link(&url, tx));
    let (id, title) = (b.id.clone(), b.title.clone());
    clickable(
        row()
            .key(format!("bookmark-{}", b.id))
            .on_layout(move |s: &mut State, r: [f32; 4]| {
                s.bookmark_bar
                    .chips
                    .insert(id.clone(), (title.clone(), r[2]));
            })
            .role("button")
            .label(b.title.clone())
            .h(CHIP_H)
            .px(8.0)
            .gap(6.0)
            .radius(CHIP_RADIUS)
            .center_y()
            .children(lead)
            .child(
                text(b.title.clone())
                    .font(TextStyle::new(CHIP_FONT, 400.0))
                    .color(t.text_body),
            ),
        t.hover_pane,
        action,
    )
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
fn more_chip(t: &Theme) -> El {
    clickable(
        row()
            .key(MORE_KEY)
            .role("button")
            .label("More bookmarks")
            .has_popup(rune::HasPopup::Menu)
            .on_layout(|s: &mut State, r: [f32; 4]| s.bookmark_bar.more_w = r[2])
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
            .child(icon(&icons::CHEVRON_DOWN, CHIP_ICON - 4.0).color(t.text_secondary)),
        t.hover_pane,
        Some(|s: &mut State, _: &mut Tx| s.open_bookmark_more()),
    )
}

/// "+ Add a bookmark" at the end of the bar.
fn add_chip(t: &Theme) -> El {
    clickable(
        row()
            .key("bookmark-add")
            .on_layout(|s: &mut State, r: [f32; 4]| s.bookmark_bar.add_w = r[2])
            .role("button")
            .label("Add a bookmark")
            .h(CHIP_H)
            .px(8.0)
            .gap(6.0)
            .radius(CHIP_RADIUS)
            .center_y()
            .child(icon(&icons::PLUS, CHIP_ICON - 2.0).color(t.text_secondary))
            .child(
                text("Add a bookmark")
                    .font(TextStyle::new(CHIP_FONT, 400.0))
                    .color(t.text_secondary),
            ),
        t.hover_pane,
        Some(|s: &mut State, tx: &mut Tx| s.open_add_bookmark(tx)),
    )
}
