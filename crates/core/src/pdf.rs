//! A PDF in the large view (D13): which page shows, its drawn picture, and what draws it.
//! Loading and the drawing thread are in `sync/pdf.rs`. `slack_pdf` draws in a child process; tests
//! put their own [`PdfDraw`] in [`crate::MediaOptions`].

use slack_pdf::{Closed, Drawer, PageText, PdfError, Rgba};
use slack_store::FileRecord;
use std::fmt;
use std::path::Path;
use std::sync::Arc;

/// The largest PDF fetched; a larger one is only downloaded.
pub(crate) const PDF_MAX: u64 = 50 * 1024 * 1024;
/// The longest side of a drawn page, in px.
pub(crate) const PAGE_PX: u32 = 2400;

/// The pages of an open document.
pub trait PdfPages: Send {
    fn page_count(&self) -> usize;
    /// Page `page` from 0, its longest side `longest_px`. May take seconds.
    fn render(&self, page: usize, longest_px: u32) -> Result<Rgba, PdfError>;
}

impl PdfPages for Drawer {
    fn page_count(&self) -> usize {
        Drawer::page_count(self)
    }

    fn render(&self, page: usize, longest_px: u32) -> Result<Rgba, PdfError> {
        Drawer::render(self, page, longest_px)
    }
}

type OpenFn = dyn Fn(&Path, Closed) -> Result<Box<dyn PdfPages>, PdfError> + Send + Sync;

/// What opens a PDF file for drawing; the system's by default.
#[derive(Clone)]
pub struct PdfDraw {
    pub(crate) open: Arc<OpenFn>,
    /// Whether the large view is offered for PDFs.
    pub(crate) available: bool,
}

impl PdfDraw {
    pub fn new(
        open: impl Fn(&Path) -> Result<Box<dyn PdfPages>, PdfError> + Send + Sync + 'static,
    ) -> Self {
        PdfDraw {
            open: Arc::new(move |path, _| open(path)),
            available: true,
        }
    }

    /// As on a system that draws no PDF.
    pub fn none() -> Self {
        PdfDraw {
            available: false,
            ..PdfDraw::new(|_| Err(PdfError::Unsupported))
        }
    }
}

impl Default for PdfDraw {
    fn default() -> Self {
        PdfDraw {
            open: Arc::new(|path, closed| {
                let program = slack_pdf::child_program().ok_or(PdfError::Broken)?;
                Ok(Box::new(Drawer::open(program, path, closed)?))
            }),
            available: slack_pdf::AVAILABLE,
        }
    }
}

impl fmt::Debug for PdfDraw {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("PdfDraw")
    }
}

/// A drawn page: opaque sRGB, four bytes a pixel.
#[derive(Clone)]
pub struct PdfPicture {
    /// From 0.
    pub page: u32,
    pub width: u32,
    pub height: u32,
    pub pixels: Arc<[u8]>,
    /// `None` when it could not be read.
    pub text: Option<PageText>,
}

/// The same drawing: the pixels are compared by identity, not byte for byte.
impl PartialEq for PdfPicture {
    fn eq(&self, other: &Self) -> bool {
        self.page == other.page && Arc::ptr_eq(&self.pixels, &other.pixels)
    }
}

impl fmt::Debug for PdfPicture {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "page {}: {} x {}", self.page, self.width, self.height)
    }
}

/// The PDF of the large view.
#[derive(Debug, Clone, PartialEq)]
pub struct PdfView {
    pub file_id: String,
    /// The page asked for, from 0.
    pub page: u32,
    /// 0 until the file is open.
    pub pages: u32,
    /// The last page drawn: it stays while the next one is drawn.
    pub picture: Option<PdfPicture>,
    pub loading: bool,
    /// Why there is nothing to show.
    pub error: Option<String>,
    /// After an `error`: the file did not arrive, so [`crate::PdfCommand::Open`] may work now.
    pub can_retry: bool,
}

impl PdfView {
    pub(crate) fn new(file_id: String) -> Self {
        PdfView {
            file_id,
            page: 0,
            pages: 0,
            picture: None,
            loading: true,
            error: None,
            can_retry: false,
        }
    }

    pub fn has_previous(&self) -> bool {
        self.page > 0
    }

    pub fn has_next(&self) -> bool {
        self.page + 1 < self.pages
    }

    /// "2 of 14"; `None` until the pages are counted.
    pub fn label(&self) -> Option<String> {
        (self.pages > 0).then(|| format!("{} of {}", self.page + 1, self.pages))
    }

    /// What a screen reader is told of the page that shows: its number and its text.
    pub fn page_description(&self) -> Option<String> {
        let picture = self.picture.as_ref()?;
        let number = format!("Page {} of {}.", picture.page + 1, self.pages);
        Some(match &picture.text {
            None => number,
            Some(t) if t.cut => format!(
                "{number} {}\nThe rest of this page's text is left out.",
                t.text
            ),
            Some(t) if t.text.is_empty() => {
                format!("{number} This page has no text. It may be a scan.")
            }
            Some(t) => format!("{number} {}", t.text),
        })
    }
}

/// Whether the large view can show `f`, on a system that draws PDFs. One over [`PDF_MAX`] is
/// only downloaded.
pub(crate) fn offered(f: &FileRecord) -> bool {
    !f.kept_outside()
        && (f.filetype.as_deref() == Some("pdf")
            || f.mimetype.as_deref() == Some("application/pdf"))
        && f.size.is_none_or(|s| s <= PDF_MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_is_described_by_its_number_and_text() {
        let mut view = PdfView::new("F1".into());
        // The page asked for is ahead of the one that shows.
        (view.page, view.pages) = (2, 5);
        assert_eq!(view.page_description(), None);
        let mut said = |text: Option<(&str, bool)>| {
            view.picture = Some(PdfPicture {
                page: 1,
                width: 1,
                height: 1,
                pixels: Arc::default(),
                text: text.map(|(text, cut)| PageText {
                    text: text.into(),
                    cut,
                }),
            });
            view.page_description().unwrap()
        };
        assert_eq!(
            said(Some(("Hello\nthere", false))),
            "Page 2 of 5. Hello\nthere"
        );
        assert_eq!(
            said(Some(("Hello", true))),
            "Page 2 of 5. Hello\nThe rest of this page's text is left out."
        );
        assert_eq!(
            said(Some(("", false))),
            "Page 2 of 5. This page has no text. It may be a scan."
        );
        assert_eq!(said(None), "Page 2 of 5.");
    }
}
