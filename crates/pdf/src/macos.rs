//! PDF pages through PDFKit, which also draws what lies on a page: filled in form fields, stamps,
//! comments. CoreGraphics alone leaves those out.
//!
//! On a worker thread: Apple restricts neither PDFDocument nor PDFPage to the main thread, in the
//! headers or the documentation (only the views are). Its Thread Safety Summary says of such
//! classes that they "can be used from any thread as long as it is only one thread at a time" and
//! that main thread only classes "are called out as such". Traced on macOS 26: opening and drawing
//! stay on the calling thread and make no view or cell. The first document sets up a part of
//! AppKit (`NSScreen`).
//!
//! Drawing carries out no action: PDFKit has no JavaScript, and links, submit actions and content
//! kept elsewhere are not fetched. The tests cover both.

use crate::{MAX_LONGEST_PX, PageText, PdfError, Rgba, text};
use objc2::AnyThread;
use objc2::rc::{Retained, autoreleasepool};
use objc2_core_foundation::CGRect;
use objc2_core_graphics::{
    CGBitmapContextCreate, CGColorSpace, CGContext, CGImageAlphaInfo, CGPDFBox, CGPDFPage,
    kCGColorSpaceSRGB,
};
use objc2_foundation::{NSString, NSURL};
use objc2_pdf_kit::{PDFDisplayBox, PDFDocument, PDFPage};
use std::panic::AssertUnwindSafe;
use std::path::Path;

/// Page sides and offsets in points outside these are nonsense. Adobe's own limit is 14 400, but
/// web pages saved as one long page go past it.
const MIN_SIDE: f64 = 1.0;
const MAX_POINTS: f64 = 1_000_000.0;

const BYTES_PER_PIXEL: usize = 4;
/// The most UTF-16 units taken of a page's text before it is cleaned: room for blank space to
/// fold and still fill the cap.
const TEXT_UNITS: usize = 16_000;

/// An open document. The file stays open until this is dropped.
pub struct Pdf {
    document: Retained<PDFDocument>,
    pages: usize,
}

// SAFETY: a PDFDocument is not bound to the thread that made it (see the top of this file) and its
// retain count is atomic. This is the only reference that outlives a call, pages included, and
// without `Sync` two threads never use it at once.
unsafe impl Send for Pdf {}

impl Pdf {
    /// The caller limits the file size.
    pub fn open(path: &Path) -> Result<Self, PdfError> {
        // A folder or a pipe: the pipe would block.
        if !std::fs::metadata(path).is_ok_and(|meta| meta.is_file()) {
            return Err(PdfError::Broken);
        }
        guarded(|| {
            let url = NSURL::from_file_path(path).ok_or(PdfError::Broken)?;
            // SAFETY: a file URL, and a new document only this thread knows.
            let document = unsafe { PDFDocument::initWithURL(PDFDocument::alloc(), &url) };
            let document = document.ok_or(PdfError::Broken)?;
            // SAFETY: the document is ours alone, as below.
            if unsafe { document.isLocked() } {
                let empty = NSString::new();
                if !unsafe { document.unlockWithPassword(&empty) } {
                    return Err(PdfError::Protected);
                }
            }
            match unsafe { document.pageCount() } {
                0 => Err(PdfError::Broken),
                pages => Ok(Self { document, pages }),
            }
        })
    }

    pub fn page_count(&self) -> usize {
        self.pages
    }

    /// Draws a page, counted from 0, as its reader sees it: cropped, turned, on white. The longest
    /// side becomes `longest_px`, at least 1 and at most [`MAX_LONGEST_PX`].
    pub fn render(&self, page: usize, longest_px: u32) -> Result<Rgba, PdfError> {
        if page >= self.pages {
            return Err(PdfError::Broken);
        }
        guarded(|| {
            // SAFETY: the index is in range, and `&self` without `Sync` is the only user.
            let page = unsafe { self.document.pageAtIndex(page) }.ok_or(PdfError::Broken)?;
            // SAFETY: as above.
            let content = unsafe { page.pageRef() }.ok_or(PdfError::Broken)?;
            let layout = Layout::of(&content, longest_px).ok_or(PdfError::Broken)?;
            draw(&page, &layout).ok_or(PdfError::Broken)
        })
    }

    /// The text of a page, cleaned; `None` when PDFKit fails.
    pub(crate) fn text(&self, page: usize) -> Option<PageText> {
        if page >= self.pages {
            return None;
        }
        guarded(|| {
            // SAFETY: as in `render`.
            let page = unsafe { self.document.pageAtIndex(page) }.ok_or(PdfError::Broken)?;
            // SAFETY: as above.
            let Some(string) = (unsafe { page.string() }) else {
                return Ok(text::clean("", false));
            };
            // Unit by unit: a huge string is never converted as a whole.
            let length = string.length();
            let mut units: Vec<u16> = (0..length.min(TEXT_UNITS))
                .map(|n| string.characterAtIndex(n))
                .collect();
            // Half a surrogate pair at the end.
            if units.last().is_some_and(|u| (0xd800..0xdc00).contains(u)) {
                units.pop();
            }
            let raw = String::from_utf16_lossy(&units);
            Ok(text::clean(&raw, length > TEXT_UNITS))
        })
        .ok()
    }
}

/// Runs calls to PDFKit with a pool, which a worker thread lacks, and an exception as `Broken`.
fn guarded<T>(calls: impl FnOnce() -> Result<T, PdfError>) -> Result<T, PdfError> {
    autoreleasepool(|_| objc2::exception::catch(AssertUnwindSafe(calls)))
        .unwrap_or(Err(PdfError::Broken))
}

struct Layout {
    width: u32,
    height: u32,
    /// Pixels a point, across and up the turned page.
    scale: (f64, f64),
}

impl Layout {
    /// `None` when the page's box is unusable.
    fn of(page: &CGPDFPage, longest_px: u32) -> Option<Self> {
        let media = Area::of(CGPDFPage::box_rect(Some(page), CGPDFBox::MediaBox))?;
        let crop = Area::of(CGPDFPage::box_rect(Some(page), CGPDFBox::CropBox))?;
        let area = media.shared_with(&crop)?;
        let (w, h) = (area.right - area.left, area.top - area.bottom);
        let quarters = CGPDFPage::rotation_angle(Some(page)).rem_euclid(360) / 90;

        let (shown_w, shown_h) = if quarters % 2 == 1 { (h, w) } else { (w, h) };
        let longest = f64::from(longest_px.clamp(1, MAX_LONGEST_PX));
        let ratio = longest / shown_w.max(shown_h);
        // At most `longest`, so the casts fit.
        let px = |side: f64| (side * ratio).round().clamp(1.0, longest) as u32;
        let (width, height) = (px(shown_w), px(shown_h));

        // Each side on its own, so the rounded picture has no blank edge.
        let scale = (f64::from(width) / shown_w, f64::from(height) / shown_h);
        Some(Self {
            width,
            height,
            scale,
        })
    }
}

/// A usable box: finite, neither tiny nor huge.
struct Area {
    left: f64,
    bottom: f64,
    right: f64,
    top: f64,
}

impl Area {
    fn of(rect: CGRect) -> Option<Self> {
        let (x, y) = (rect.origin.x, rect.origin.y);
        let (w, h) = (rect.size.width, rect.size.height);
        // The corner may come from either side, so the size can be negative.
        Self {
            left: x.min(x + w),
            bottom: y.min(y + h),
            right: x.max(x + w),
            top: y.max(y + h),
        }
        .checked()
    }

    fn shared_with(&self, other: &Self) -> Option<Self> {
        Self {
            left: self.left.max(other.left),
            bottom: self.bottom.max(other.bottom),
            right: self.right.min(other.right),
            top: self.top.min(other.top),
        }
        .checked()
    }

    /// Written so that a NaN fails.
    fn checked(self) -> Option<Self> {
        let edges = [self.left, self.bottom, self.right, self.top];
        let sane = edges.iter().all(|edge| edge.abs() <= MAX_POINTS)
            && self.right - self.left >= MIN_SIDE
            && self.top - self.bottom >= MIN_SIDE;
        sane.then_some(self)
    }
}

fn draw(page: &PDFPage, layout: &Layout) -> Option<Rgba> {
    let (width, height) = (layout.width as usize, layout.height as usize);
    let row = width.checked_mul(BYTES_PER_PIXEL)?;
    // All bytes 255: opaque white paper.
    let mut pixels = vec![255u8; row.checked_mul(height)?];
    // SAFETY: a constant string of the framework, set before `main`.
    let srgb = CGColorSpace::with_name(Some(unsafe { kCGColorSpaceSRGB }))?;
    // SAFETY: `pixels` holds `height` rows of `row` bytes, is not touched or moved while the
    // context lives, and outlives it.
    let context = unsafe {
        CGBitmapContextCreate(
            pixels.as_mut_ptr().cast(),
            width,
            height,
            8,
            row,
            Some(&srgb),
            CGImageAlphaInfo::PremultipliedLast.0,
        )
    }?;
    CGContext::scale_ctm(Some(&context), layout.scale.0, layout.scale.1);
    // Turns the page and moves its corner to the origin by itself.
    // SAFETY: only this thread uses the page, and the context is a live bitmap.
    unsafe { page.drawWithBox_toContext(PDFDisplayBox::CropBox, &context) };
    // The context writes to `pixels`: it goes first.
    drop(context);
    Some(Rgba {
        width: layout.width,
        height: layout.height,
        pixels,
        text: None,
    })
}
