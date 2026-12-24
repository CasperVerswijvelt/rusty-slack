//! Draws the pages of a PDF as pictures, on macOS, with their filled in form fields, stamps and
//! comments. Runs no script and fetches nothing. Knows nothing of Rune or `slack-core`.
//!
//! Drawing blocks: call it off the UI thread. [`Pdf`] is `Send` but not `Sync`: open it on or
//! move it to a worker, and only one thread draws at a time. A hostile file can draw for a long
//! time and cannot be stopped, so give it a thread the rest of the app does not wait on.

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
pub use macos::Pdf;

#[cfg(not(target_os = "macos"))]
mod stub;
#[cfg(not(target_os = "macos"))]
pub use stub::Pdf;

/// Whether this system can draw a PDF. Without it `Pdf::open` always gives `Unsupported`.
pub const AVAILABLE: bool = cfg!(target_os = "macos");

/// The most `Pdf::render` draws on the longest side, whatever it is asked: 64 MB a page.
pub const MAX_LONGEST_PX: u32 = 4096;

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum PdfError {
    #[error("the PDF needs a password")]
    Protected,
    #[error("the PDF cannot be read")]
    Broken,
    #[error("PDF pages are not supported here")]
    Unsupported,
}

/// A drawn page: opaque sRGB, four bytes a pixel, rows from the top without padding.
#[derive(Clone, PartialEq, Eq)]
pub struct Rgba {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

impl std::fmt::Debug for Rgba {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Rgba({} x {})", self.width, self.height)
    }
}
