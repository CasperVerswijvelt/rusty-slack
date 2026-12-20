//! Web-only methods, as `impl Client` blocks kept apart from the transport in `client.rs`.

mod channels;
mod compose;
mod content;
mod edge;
mod files;
mod sections;
mod views;

pub use edge::EdgeFilter;
