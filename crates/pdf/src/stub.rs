use crate::{PdfError, Rgba};
use std::path::Path;

/// Never opened on this system.
pub enum Pdf {}

impl Pdf {
    pub fn open(_path: &Path) -> Result<Self, PdfError> {
        Err(PdfError::Unsupported)
    }

    pub fn page_count(&self) -> usize {
        match *self {}
    }

    pub fn render(&self, _page: usize, _longest_px: u32) -> Result<Rgba, PdfError> {
        match *self {}
    }
}
