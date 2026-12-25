//! A PDF in the large view (D13): which page shows, its drawn picture, and what draws it.
//! Loading and the drawing thread are in `sync/pdf.rs`. `slack_pdf` draws in a child process; tests
//! put their own [`PdfDraw`] in [`crate::MediaOptions`].

use slack_pdf::{Closed, Drawer, PdfError, Rgba};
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
    /// As [`crate::TextView::deleted`].
    pub deleted: bool,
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
            deleted: false,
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
}

/// Whether the large view can show `f`, on a system that draws PDFs. A file kept outside Slack
/// is never fetched, and one over [`PDF_MAX`] is only downloaded.
pub(crate) fn offered(f: &FileRecord) -> bool {
    let mode = f.mode.as_deref().unwrap_or("");
    !f.is_external
        && !matches!(mode, "external" | "post" | "space" | "docs")
        && (f.filetype.as_deref() == Some("pdf")
            || f.mimetype.as_deref() == Some("application/pdf"))
        && f.size.is_none_or(|s| s <= PDF_MAX)
}
