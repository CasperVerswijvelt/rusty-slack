//! Mrkdwn parsing, view rows, cache-first sync and demo data. No Rune.

mod demo;
mod emoji_alias;
pub mod layout;
mod model;
mod mrkdwn;
mod source;
mod sync;
mod tz;
mod view;

pub use mrkdwn::{NameLookup, Span, TextStyle, parse_mrkdwn};
pub use source::{SlackSource, Source};
pub use sync::{Command, Core, Status, ViewState};
pub use tz::{system_tz, tz_from};
pub use view::{
    ChannelKind, ChannelRow, MessageRow, SidebarSection, badge_text, initial, message_rows,
    reply_label, sidebar,
};
