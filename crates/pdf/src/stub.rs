use crate::{Closed, PdfError, Rgba};
use std::path::Path;

/// Never opened on this system.
pub enum Drawer {}

impl Drawer {
    pub fn open(_program: &Path, _file: &Path, _closed: Closed) -> Result<Self, PdfError> {
        Err(PdfError::Unsupported)
    }

    pub fn page_count(&self) -> usize {
        match *self {}
    }

    pub fn render(&self, _page: usize, _longest_px: u32) -> Result<Rgba, PdfError> {
        match *self {}
    }
}
