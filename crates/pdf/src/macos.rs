//! PDF pages through CoreGraphics.

use crate::{MAX_LONGEST_PX, PdfError, Rgba};
use objc2::rc::autoreleasepool;
use objc2_core_foundation::{CFRetained, CFURL, CGAffineTransform, CGRect};
use objc2_core_graphics::{
    CGBitmapContextCreate, CGColorSpace, CGContext, CGImageAlphaInfo, CGPDFBox, CGPDFDocument,
    CGPDFPage, kCGColorSpaceSRGB,
};
use std::path::Path;
use std::ptr::NonNull;

/// Page sides and offsets in points outside these are nonsense. Adobe's own limit is 14 400, but
/// web pages saved as one long page go past it.
const MIN_SIDE: f64 = 1.0;
const MAX_POINTS: f64 = 1_000_000.0;

const BYTES_PER_PIXEL: usize = 4;

/// An open document. The file stays open until this is dropped.
pub struct Pdf {
    document: CFRetained<CGPDFDocument>,
    pages: usize,
}

// SAFETY: a CGPDFDocument is not bound to the thread that made it and its retain count is atomic.
// This is the only reference, and without `Sync` two threads never use it at once.
unsafe impl Send for Pdf {}

impl Pdf {
    /// The caller limits the file size.
    pub fn open(path: &Path) -> Result<Self, PdfError> {
        // A folder or a pipe: the pipe would block.
        if !std::fs::metadata(path).is_ok_and(|meta| meta.is_file()) {
            return Err(PdfError::Broken);
        }
        autoreleasepool(|_| {
            let url = CFURL::from_file_path(path).ok_or(PdfError::Broken)?;
            let document = CGPDFDocument::with_url(Some(&url)).ok_or(PdfError::Broken)?;
            if !CGPDFDocument::is_unlocked(Some(&document)) {
                let empty = NonNull::from(c"").cast();
                // SAFETY: `empty` is a C string that lives as long as the program.
                if !unsafe { CGPDFDocument::unlock_with_password(Some(&document), empty) } {
                    return Err(PdfError::Protected);
                }
            }
            match CGPDFDocument::number_of_pages(Some(&document)) {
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
    ///
    /// CoreGraphics leaves annotations out: filled in form fields, stamps, comments.
    pub fn render(&self, page: usize, longest_px: u32) -> Result<Rgba, PdfError> {
        if page >= self.pages {
            return Err(PdfError::Broken);
        }
        autoreleasepool(|_| {
            let page = CGPDFDocument::page(Some(&self.document), page + 1);
            let page = page.ok_or(PdfError::Broken)?;
            let layout = Layout::of(&page, longest_px).ok_or(PdfError::Broken)?;
            draw(&page, &layout).ok_or(PdfError::Broken)
        })
    }
}

struct Layout {
    width: u32,
    height: u32,
    /// Page points to pixels, counted from the bottom left.
    transform: CGAffineTransform,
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
        let scale = longest / shown_w.max(shown_h);
        // At most `longest`, so the casts fit.
        let px = |side: f64| (side * scale).round().clamp(1.0, longest) as u32;
        let (width, height) = (px(shown_w), px(shown_h));

        // Clockwise turns, on a page moved to the origin.
        let (a, b, c, d, x, y) = match quarters {
            1 => (0.0, -1.0, 1.0, 0.0, 0.0, w),
            2 => (-1.0, 0.0, 0.0, -1.0, w, h),
            3 => (0.0, 1.0, -1.0, 0.0, h, 0.0),
            _ => (1.0, 0.0, 0.0, 1.0, 0.0, 0.0),
        };
        // Each side on its own, so the rounded picture has no blank edge.
        let (sx, sy) = (f64::from(width) / shown_w, f64::from(height) / shown_h);
        let transform = CGAffineTransform {
            a: a * sx,
            b: b * sy,
            c: c * sx,
            d: d * sy,
            tx: (x - a * area.left - c * area.bottom) * sx,
            ty: (y - b * area.left - d * area.bottom) * sy,
        };
        Some(Self {
            width,
            height,
            transform,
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

fn draw(page: &CGPDFPage, layout: &Layout) -> Option<Rgba> {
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
    CGContext::concat_ctm(Some(&context), layout.transform);
    CGContext::draw_pdf_page(Some(&context), Some(page));
    // The context writes to `pixels`: it goes first.
    drop(context);
    Some(Rgba {
        width: layout.width,
        height: layout.height,
        pixels,
    })
}
