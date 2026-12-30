//! Draws the pages of a PDF as pictures, on macOS, with their filled in form fields, stamps and
//! comments. Runs no script and fetches nothing. Knows nothing of Rune or `slack-core`.
//!
//! A hostile file can draw for ever, take all memory or crash the reader. So [`Drawer`] draws in a
//! child process: the app itself, started again with a hidden argument that [`child_entry`] takes.
//! It is ended when its document closes, or when it takes too long or too much memory. `Pdf` is
//! what draws inside the child.
//!
//! Calls block: keep them off the UI thread.

#[cfg(target_os = "macos")]
mod child;
#[cfg(target_os = "macos")]
mod drawer;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
mod text;
#[cfg(target_os = "macos")]
mod wire;
#[cfg(target_os = "macos")]
pub use {drawer::Drawer, macos::Pdf, wire::CHILD_ARG};

#[cfg(not(target_os = "macos"))]
mod stub;
#[cfg(not(target_os = "macos"))]
pub use stub::Drawer;

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// Whether this system can draw a PDF. Without it `Drawer::open` always gives `Unsupported`.
pub const AVAILABLE: bool = cfg!(target_os = "macos");

/// The most that is drawn on the longest side of a page, whatever is asked: 64 MB a page.
pub const MAX_LONGEST_PX: u32 = 4096;

/// Says whether the document was closed, so that a running call ends.
pub type Closed = Box<dyn Fn() -> bool + Send>;

static CHILD_PROGRAM: OnceLock<PathBuf> = OnceLock::new();

/// The first line of `main`. In a drawing child it serves the document and never returns;
/// otherwise it notes that this program can be started as one.
pub fn child_entry() {
    #[cfg(target_os = "macos")]
    {
        let mut arguments = std::env::args_os().skip(1);
        if arguments.next().is_some_and(|first| first == CHILD_ARG) {
            child::serve(arguments.next());
        }
        if let Ok(program) = std::env::current_exe() {
            set_child_program(program);
        }
    }
}

/// For tests, whose own program is no child: one that calls [`child_entry`]. The first one stays.
pub fn set_child_program(program: PathBuf) {
    let _ = CHILD_PROGRAM.set(program);
}

/// `None` where neither of the above ran: a program that is no child is never started as one, as
/// it could start itself without end.
pub fn child_program() -> Option<&'static Path> {
    CHILD_PROGRAM.get().map(PathBuf::as_path)
}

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
    /// Only a [`Drawer`] fills it in. `None` when it could not be read.
    pub text: Option<PageText>,
}

/// A page's text, without control and bidi characters. At most 4,000 characters.
#[derive(Clone, PartialEq, Eq)]
pub struct PageText {
    /// Empty on a page without any, such as a scan.
    pub text: std::sync::Arc<str>,
    /// The page has more.
    pub cut: bool,
}

/// Without the text, which is the file's content.
impl std::fmt::Debug for PageText {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "PageText(cut: {})", self.cut)
    }
}

impl std::fmt::Debug for Rgba {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Rgba({} x {})", self.width, self.height)
    }
}
