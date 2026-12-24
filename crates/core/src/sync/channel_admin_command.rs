//! The commands of a channel's settings, [`crate::Command::ChannelAdmin`].

use crate::channel_admin::Posting;

/// Rules: `sync/channel_admin.rs`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChannelAdminCommand {
    /// Opens the archived `channel` again, with you in it.
    Unarchive {
        channel: String,
    },
    /// Turns the public `channel` into a private one.
    MakePrivate {
        channel: String,
    },
    SetPosting {
        channel: String,
        posting: Posting,
    },
}
