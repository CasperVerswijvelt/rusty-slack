//! The toast: one short line over the window, cleared by a timer (P1). A newer toast
//! replaces the older one and its timer.

use super::{Command, Ctx, on_archived};
use crate::source::SlackSource;
use slack_store::ConversationKind;
use std::sync::Arc;
use std::time::Duration;

/// How long a toast stays.
const TOAST_FOR: Duration = Duration::from_secs(5);
/// How long a toast with an undo stays.
pub(super) const UNDO_TOAST_FOR: Duration = Duration::from_secs(10);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Toast {
    /// Plain words: no URL, token or cookie.
    pub text: String,
    /// Sent when the user picks the action: Undo, or `label`.
    pub undo: Option<Command>,
    /// The action's words: "Undo" unless the toast says otherwise.
    pub label: String,
    /// Counts toasts: a new value is a new toast, also with the same text.
    pub seq: u64,
}

/// The shown toast and the last seq handed out.
#[derive(Debug, Default)]
pub(crate) struct ToastState {
    pub current: Option<Toast>,
    seq: u64,
}

impl<S: SlackSource + 'static> Ctx<S> {
    /// Shows `text` (with an `undo` command, if any) in place of any toast, publishes, and
    /// clears it after 5 s, 10 s with an undo.
    pub(crate) fn toast(self: &Arc<Self>, text: impl Into<String>, undo: Option<Command>) {
        self.toast_action(text, "Undo", undo);
    }

    /// [`crate::model::Model::refuses_sends`], with the toast that says so.
    pub(super) fn refused_send(self: &Arc<Self>, channel: &str) -> bool {
        let refused = self.model.lock().unwrap().refuses_sends(channel);
        if refused {
            self.toast(super::recording::NO_CONVERSATION, None);
        }
        refused
    }

    /// Slack refused a message to `channel` as archived: known from now, also before its event
    /// arrives, and said as a refusal before sending is. A DM keeps its row.
    pub(super) fn answered_archived(self: &Arc<Self>, channel: &str) {
        let is_channel = (self.model.lock().unwrap().details_conv(channel))
            .is_some_and(|c| c.kind == ConversationKind::Channel);
        if is_channel {
            on_archived(self, channel, true);
        }
        self.toast(super::recording::NO_CONVERSATION, None);
    }

    /// As [`Ctx::toast`] with an action named `label` (such as "View") that sends `action`.
    pub(crate) fn toast_action(
        self: &Arc<Self>,
        text: impl Into<String>,
        label: &str,
        undo: Option<Command>,
    ) {
        let wait = if undo.is_some() {
            UNDO_TOAST_FOR
        } else {
            TOAST_FOR
        };
        let seq = {
            let mut m = self.model.lock().unwrap();
            m.toast.seq += 1;
            let seq = m.toast.seq;
            m.toast.current = Some(Toast {
                text: text.into(),
                undo,
                label: label.into(),
                seq,
            });
            seq
        };
        self.publish();
        let ctx = self.clone();
        tokio::spawn(async move {
            tokio::time::sleep(wait).await;
            let cleared = {
                let mut m = ctx.model.lock().unwrap();
                let ours = m.toast.current.as_ref().is_some_and(|t| t.seq == seq);
                if ours {
                    m.toast.current = None;
                }
                ours
            };
            if cleared {
                ctx.publish();
            }
        });
    }

    /// A failed write: a dead session signs out, anything else shows `text` (or only
    /// publishes without one).
    pub(crate) fn write_failed(self: &Arc<Self>, e: slack_api::Error, text: Option<&str>) {
        match (e, text) {
            (e @ slack_api::Error::InvalidAuth, _) => self.fail(e.into()),
            (_, Some(text)) => self.toast(text, None),
            (_, None) => self.publish(),
        }
    }
}
