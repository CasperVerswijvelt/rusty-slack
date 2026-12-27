//! Web-only methods, as `impl Client` blocks kept apart from the transport in `client.rs`.

mod apps;
mod channels;
mod compose;
mod content;
mod conversations;
mod dialogs;
mod edge;
mod files;
mod notify;
mod profile;
mod sections;
mod views;

pub use edge::{EDGE_SEARCH_COUNT, EdgeFilter};
#[cfg(test)]
pub(crate) use {compose::gif_pref, edge::users_of, views::by_channel};
