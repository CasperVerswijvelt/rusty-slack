//! Views: pane views shown in place of a conversation (Unreads, Threads, Files) and side lists
//! shown in place of the channel sidebar (DMs, Activity, Later; D21). Their data ready to draw,
//! the state behind it, and the sidebar's top group. Fetching lives in `sync/views.rs`.

mod build;
mod data;
mod side_lists;
mod state;
mod thread_state;
mod threads;
mod unread_sections;
mod unreads;

pub(crate) use build::dm_time_label;
pub use data::*;
pub(crate) use side_lists::SideChoices;
pub use side_lists::{ActivityKinds, DmList, SideChoice, SideEmpty, Visible, name_matches};
pub(crate) use state::{FetchedFor, Group, UNREAD_GROUPS, UNREAD_MESSAGES, Views};
pub(crate) use threads::{GapThread, thread_entry};
pub use unread_sections::{UnreadScope, UnreadSection};
pub use unreads::{UnreadEmpty, UnreadFilter, UnreadList, UnreadSort};
