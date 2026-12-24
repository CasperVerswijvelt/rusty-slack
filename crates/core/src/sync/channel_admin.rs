//! A channel's settings: unarchive, change to private and posting permissions. What each
//! command does is on [`ChannelAdminCommand`].

use super::ChannelAdminCommand;
use super::serve::Ctx;
use crate::source::SlackSource;
use std::sync::Arc;

pub(super) fn handle<S: SlackSource + 'static>(_ctx: &Arc<Ctx<S>>, cmd: ChannelAdminCommand) {
    match cmd {
        // Nothing sends these yet: T4 of docs/plans/channel-admin.md.
        ChannelAdminCommand::Unarchive { .. }
        | ChannelAdminCommand::MakePrivate { .. }
        | ChannelAdminCommand::SetPosting { .. } => {}
    }
}
