//! The commands of a channel's settings, [`crate::Command::ChannelAdmin`].

use crate::channel_admin::Posting;

/// Rules: `sync/channel_admin.rs`. A refusal is a toast.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChannelAdminCommand {
    /// Opens the archived `channel` again, with you in it, once Slack accepts.
    Unarchive { channel: String },
    /// Turns the public `channel` into a private one: shown at once.
    MakePrivate { channel: String },
    /// Shown at once.
    SetPosting { channel: String, posting: Posting },
    /// "Close Channel" of the archived bar: back to the conversation opened last that is still
    /// in the sidebar, else Home.
    Close { channel: String },
}
