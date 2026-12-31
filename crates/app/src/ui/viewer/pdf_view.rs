//! The large view of a PDF (D13): the page core drew, shown, zoomed and panned as a picture,
//! with Previous and Next under it. Core decides which page shows ([`PdfView`]); this holds the
//! one page's pixels and draws.

use super::super::{State, icons, switcher, theme::*};
use super::{controls::glyph_button, failure_buttons, white};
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
    /// `pixels` hold a page.
    shown: bool,
}

impl State {
    pub(super) fn load_pdf(&mut self, v: &ImageViewer) {
        self.pdf_page = PdfPage::default();
        self.command(Command::Pdf(PdfCommand::Open {
            file_id: v.file_id.clone(),
            message: v.message(),
        }));
    }

    /// The large view of a PDF closed: core frees its pictures, and so does this.
    pub(in crate::ui) fn drop_pdf(&mut self) {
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
            self.pdf_page = PdfPage::default();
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
        self.pdf_page.shown = true;
    }

    /// Nothing is waiting on a page (`--snap` waits for this).
    pub(in crate::ui) fn pdf_settled(&self) -> bool {
        let open = (self.viewer.as_ref()).is_some_and(|v| v.kind == ViewerKind::Pdf);
        !open
            || shown(self)
                .is_none_or(|p| !p.loading && (p.picture.is_none() || self.pdf_page.fitted))
    }

    pub(super) fn turn_pdf(&mut self, step: i32) {
        let can = shown(self).is_some_and(|p| match step {
            ..0 => p.has_previous(),
            _ => p.has_next(),
        });
        if can {
            self.command(Command::Pdf(PdfCommand::Page { step }));
        }
    }

    /// Page Up and Page Down turn the page, and so do Left and Right on a fitted one: on a
    /// zoomed page they pan.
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

const PAGE: &str = "viewer-pdf-page";

/// See [`State::document_stage`].
pub(super) fn stage(s: &State) -> &'static str {
    match shown(s) {
        Some(p) if p.error.is_some() => "viewer-pdf-failed",
        Some(p) if p.picture.is_some() && s.pdf_page.shown => PAGE,
        _ => "viewer-pdf-loading",
    }
}

/// What a screen reader is told of the page, once one shows.
pub(super) fn description(s: &State) -> Option<String> {
    shown(s).filter(|_| has_page(s))?.page_description()
}

/// Whether there is a page to zoom.
pub(super) fn has_page(s: &State) -> bool {
    stage(s) == PAGE
}

/// What the stage holds: `page` once there is one, till then a note. A change between them
/// fades through; a page turned changes at once.
pub(super) fn layer(s: &State, v: &ImageViewer, page: El, t: &Theme) -> El {
    let all = |e: El| e.pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0));
    let content = if has_page(s) {
        el().child(page)
    } else {
        el().center().child(note(s, v, t))
    };
    all(switcher::fade_through(stage(s), all(content)))
}

/// That it is loading, or why it cannot show, with Retry and Download.
fn note(s: &State, v: &ImageViewer, t: &Theme) -> El {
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
        .on_press(|_: &mut State| {})
        // Not a control: that press only stops the scrim's.
        .role("group")
        .focusable(false);
    match shown(s).and_then(|p| Some((p.error.clone()?, p.can_retry))) {
        Some((why, retry)) => card.child(words(why).role("alert")).child(failure_buttons(
            s,
            v,
            retry,
            "viewer-pdf",
            t,
        )),
        None => card.child(words("Loading…".into()).role("status")),
    }
}

/// Previous, "2 of 14" and Next, at the bottom centre of a panel `panel_w` wide; `None` until
/// the pages are counted.
pub(super) fn pager(s: &State, panel_w: f32, t: &Theme) -> Option<El> {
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
                t,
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
                t,
                "viewer-page-next",
                "Next page",
                &icons::ARROW_RIGHT_16,
                GLYPH,
                next,
            )),
    )
}
