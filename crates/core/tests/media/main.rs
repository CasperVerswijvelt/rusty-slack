//! One test binary for the media suite.

mod media_support;

mod clips;
mod download_all;
mod downloads;
mod loader;
mod open;
mod pdf;
#[cfg(target_os = "macos")]
mod pdf_child;
mod texts;
