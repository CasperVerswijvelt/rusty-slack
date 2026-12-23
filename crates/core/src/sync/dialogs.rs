//! The dialogs an app opens: their events, and what the user does in them.

use super::Command;
use super::serve::Ctx;
use crate::interact::Choice;
use crate::source::SlackSource;
use std::sync::Arc;

pub(super) fn handle<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, cmd: Command) {
    if let Command::SetDialogText { id, text } = cmd {
        ctx.model
            .lock()
            .unwrap()
            .dialogs
            .input(&id, Choice::Text(text.0));
        ctx.publish();
    }
}
