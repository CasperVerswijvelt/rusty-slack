//! Bookmarks (D14): the bar under the channel header, the header's "Add a bookmark" button and the
//! add form. The bar draws `ViewState::bookmarks` and exists only while the channel has some; it
//! appears and disappears as a size change over `Motion::MEDIUM`. A chip opens its link in the
//! browser (one without a link renders disabled). The form is the generic form modal with a Link
//! and an optional Name field; core's answer (`ViewState::bookmark_add`) closes it or shows its error.

use super::{
    State, attachments,
    clickable::clickable,
    emoji_picker,
    form_modal::{Spec, Submit},
    icons,
    switcher::{fade_through_slot, instant},
    theme::*,
};
use rune::{El, TextStyle, Tx, el, icon, row, text};
use slack_core::{BookmarkIcon, BookmarkRow, Command, ViewState};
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
    // The chips sit out of flow in a clipped box: their width never widens the pane.
    let chips = row()
        .absolute(0.0, 0.0)
        .h(BAR_H)
        .px(BAR_PAD_X)
        .gap(CHIP_GAP)
        .center_y()
        .children(s.view_state().bookmarks.iter().map(|b| chip(s, b, t)))
        .child(add_chip(t));
    // The hairline sits inside the bar's height, over the chips' box: a sibling under it was lost
    // in the size-animated slot.
    row()
        .w_full()
        .min_w(0.0)
        .h(BAR_H)
        .clip_soft(0.0)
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
    let action = b.link.clone().map(|url| {
        move |_: &mut State, tx: &mut Tx| {
            let _ = tx.open_url(url.as_str());
        }
    });
    clickable(
        row()
            .key(format!("bookmark-{}", b.id))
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

fn mark(glyph: &'static rune::Icon, t: &Theme) -> El {
    row()
        .size(CHIP_ICON, CHIP_ICON)
        .center()
        .child(icon(glyph, CHIP_ICON - 2.0).color(t.text_secondary))
}

/// "+ Add a bookmark" at the end of the bar.
fn add_chip(t: &Theme) -> El {
    clickable(
        row()
            .key("bookmark-add")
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
