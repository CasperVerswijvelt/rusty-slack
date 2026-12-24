//! The large view of a PDF (D13): the page core drew, shown, zoomed and panned as a picture,
//! with Previous and Next under it. Core decides which page shows ([`PdfView`]); this holds the
//! one page's pixels and draws.

use super::super::{
    State,
    files::{card_button, download_parts},
    icons,
    theme::*,
};
use super::{controls::glyph_button, white};
use rune::{Color, El, Key, KeyEvent, Pixels, TextStyle, col, el, row, text};
use slack_core::{Command, ImageViewer, PdfCommand, PdfPicture, PdfView, ViewerKind};

const PAGER_W: f32 = 150.0;
const PAGER_H: f32 = 31.5;
/// From the panel's bottom edge, level with the controls beside it.
const BOTTOM: f32 = 10.5;
const GLYPH: f32 = 16.0;

/// The page on screen. The pixels keep the last one until the next has been taken in.
#[derive(Default)]
pub(in crate::ui) struct PdfPage {
    pub(super) pixels: Pixels,
    sent: Option<PdfPicture>,
    /// The viewer has been fitted to `sent`.
    fitted: bool,
}

impl State {
    /// Asks core for the PDF of the large view (also to retry).
    pub(super) fn load_pdf(&mut self, v: &ImageViewer) {
        self.pdf_page = PdfPage::default();
        self.command(Command::Pdf(PdfCommand::Open {
            file_id: v.file_id.clone(),
            message: v.message(),
        }));
    }

    /// The large view of a PDF closed: core frees its pictures, and so does this.
    pub(super) fn drop_pdf(&mut self) {
        self.pdf_page = PdfPage::default();
        self.command(Command::Pdf(PdfCommand::Close));
    }

    /// Takes a newly drawn page from the view. The viewer is fitted to it once its pixels are
    /// in, so the old page is never stretched to the new size.
    pub(in crate::ui) fn sync_pdf(&mut self) {
        if !(self.viewer.as_ref()).is_some_and(|v| v.kind == ViewerKind::Pdf) {
            return;
        }
        let Some(picture) = shown(self).and_then(|p| p.picture.clone()) else {
            return;
        };
        let size = (picture.width, picture.height);
        if self.pdf_page.sent.as_ref() != Some(&picture) {
            let pixels = self.pdf_page.pixels.clone();
            // Without a decoder (a headless run) there is nothing to wait for.
            let waits = self.media.upload(&pixels, size, picture.pixels.clone());
            self.pdf_page.sent = Some(picture);
            self.pdf_page.fitted = false;
            if !waits {
                self.fit_page(size);
            }
        }
        if !self.pdf_page.fitted && self.pdf_page.pixels.size() == size {
            self.fit_page(size);
        }
    }

    fn fit_page(&mut self, size: (u32, u32)) {
        if let Some(v) = self.viewer.as_mut() {
            v.show_page(size);
        }
        self.pdf_page.fitted = true;
    }

    /// Nothing is waiting on a page (`--snap` waits for this).
    pub(in crate::ui) fn pdf_settled(&self) -> bool {
        let open = (self.viewer.as_ref()).is_some_and(|v| v.kind == ViewerKind::Pdf);
        !open
            || shown(self)
                .is_none_or(|p| !p.loading && (p.picture.is_none() || self.pdf_page.fitted))
    }

    fn turn_pdf(&mut self, step: i32) {
        let can = shown(self).is_some_and(|p| match step {
            ..0 => p.has_previous(),
            _ => p.has_next(),
        });
        if can {
            self.command(Command::Pdf(PdfCommand::Page { step }));
        }
    }

    /// Left and Right, or Page Up and Page Down, turn the page.
    pub(super) fn pdf_key(&mut self, ev: &KeyEvent) -> bool {
        if ev.mods != rune::Mods::NONE {
            return false;
        }
        match ev.key {
            Key::Left | Key::PageUp => self.turn_pdf(-1),
            Key::Right | Key::PageDown => self.turn_pdf(1),
            _ => return false,
        }
        true
    }
}

/// Core's state of the file the viewer is open on.
fn shown(s: &State) -> Option<&PdfView> {
    let file = &s.viewer.as_ref()?.file_id;
    (s.view_state().pdf_view.as_ref()).filter(|p| &p.file_id == file)
}

/// Whether there is a page to zoom.
pub(super) fn has_page(s: &State) -> bool {
    shown(s).is_some_and(|p| p.picture.is_some() && p.error.is_none())
}

/// Over the stage while there is no page: that it is loading, or why it cannot show, with
/// Download.
pub(super) fn note(s: &State, v: &ImageViewer, t: &Theme) -> Option<El> {
    if has_page(s) {
        return None;
    }
    let words = |words: String| {
        text(words)
            .font(TextStyle::new(BODY_FONT, 400.0))
            .color(t.text_strong)
    };
    let card = col()
        .key("viewer-pdf-note")
        .px(z(20.0))
        .py(z(14.0))
        .gap(z(10.0))
        .center()
        .radius(8.0)
        .fill(t.pane_bg)
        // A press on the card is not one on the scrim.
        .on_press(|_: &mut State| {});
    let card = match shown(s).and_then(|p| p.error.clone()) {
        Some(why) => {
            let (label, _, download) = download_parts(s, &v.channel, &v.ts, &v.file_id);
            // There is nothing to load again here: a retry is of the download.
            let label = match label {
                "Open downloaded file" => "Open",
                "Retry download" => "Retry",
                other => other,
            };
            card.child(words(why)).child(card_button(
                "viewer-pdf-download".into(),
                label,
                t,
                download.filter(|_| v.downloadable && s.can_still_download(v)),
            ))
        }
        None => card.child(words("Loading…".into())),
    };
    Some(
        el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .center()
            .child(card),
    )
}

/// Previous, "2 of 14" and Next, at the bottom centre of a panel `panel_w` wide; `None` until
/// the pages are counted.
pub(super) fn pager(s: &State, panel_w: f32) -> Option<El> {
    let view = shown(s)?;
    let label = view.label()?;
    let previous = view
        .has_previous()
        .then_some(|s: &mut State| s.turn_pdf(-1));
    let next = view.has_next().then_some(|s: &mut State| s.turn_pdf(1));
    Some(
        row()
            .key("viewer-pager")
            .pin(Some((panel_w - PAGER_W) / 2.0), None, None, Some(BOTTOM))
            .w(PAGER_W)
            .h(PAGER_H)
            .radius(6.0)
            .border(1.0, white(0x2e))
            .fill(Color::srgba(0x070910cc))
            .center_y()
            .on_press(|_: &mut State| {})
            .child(glyph_button(
                "viewer-page-previous",
                "Previous page",
                &icons::ARROW_LEFT_16,
                GLYPH,
                previous,
            ))
            .child(
                row().grow(1.0).center().child(
                    text(label)
                        .font(TextStyle::new(12.0, 600.0))
                        .color(Color::WHITE)
                        .nowrap(),
                ),
            )
            .child(glyph_button(
                "viewer-page-next",
                "Next page",
                &icons::ARROW_RIGHT_16,
                GLYPH,
                next,
            )),
    )
}
