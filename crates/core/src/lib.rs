//! Mrkdwn parsing and view rows. Pure data, no I/O.

mod emoji_alias;
mod mrkdwn;
mod view;

pub use mrkdwn::{NameLookup, Span, TextStyle, parse_mrkdwn};
pub use view::{ChannelKind, ChannelRow, MessageRow, SidebarSection, message_rows, sidebar};
