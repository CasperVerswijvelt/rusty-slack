//! The toast: one short line over the window, cleared by a timer (P1). A newer toast
//! replaces the older one and its timer. The timer waits while the toast is held.

use super::ctx::try_again;
use super::{Command, Ctx, on_archived};
use crate::source::SlackSource;
use slack_store::ConversationKind;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::watch;

/// How long a toast stays.
const TOAST_FOR: Duration = Duration::from_secs(5);
/// How long a toast with an undo stays.
const UNDO_TOAST_FOR: Duration = Duration::from_secs(20);
/// How long a toast with another action stays.
const ACTION_TOAST_FOR: Duration = Duration::from_secs(10);
/// How long a toast with an action stays while a screen reader is on. Not for ever: window
/// managers and password tools count as one too.
const READER_TOAST_FOR: Duration = Duration::from_secs(60);
/// The least a toast stays after it was held.
const LEFT_AFTER_HOLD: Duration = Duration::from_secs(3);
const UNDO: &str = "Undo";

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

impl Toast {
    /// What the undo key sends: the action, when it is an undo.
    pub fn key_undo(&self) -> Option<&Command> {
        self.undo.as_ref().filter(|_| self.label == UNDO)
    }
}

/// The shown toast and the last seq handed out.
#[derive(Debug, Default)]
pub(crate) struct ToastState {
    pub current: Option<Toast>,
    seq: u64,
    /// The toast the pointer or the focus is on.
    pub over: Option<u64>,
    /// A screen reader (any accessibility client) is on.
    pub reader: bool,
    /// Wakes the timers: a hold changed or a toast was replaced.
    pub changed: watch::Sender<()>,
}

impl ToastState {
    /// Whether the shown toast's time stands still.
    fn held(&self) -> bool {
        let shown = self.current.as_ref();
        shown.is_some_and(|t| self.over == Some(t.seq))
    }

    /// How long the shown toast stays in all, `wait` without a screen reader.
    fn stays(&self, wait: Duration) -> Duration {
        let action = self.current.as_ref().is_some_and(|t| t.undo.is_some());
        match self.reader && action {
            true => READER_TOAST_FOR,
            false => wait,
        }
    }
}

impl<S: SlackSource + 'static> Ctx<S> {
    /// Shows `text` (with an `undo` command, if any) in place of any toast, publishes, and
    /// clears it after 5 s, 20 s with an undo.
    pub(crate) fn toast(self: &Arc<Self>, text: impl Into<String>, undo: Option<Command>) {
        self.toast_action(text, UNDO, undo);
    }

    /// Changes what holds the toast and wakes its timer.
    pub(super) fn hold_toast(&self, set: impl FnOnce(&mut ToastState)) {
        let mut m = self.model.lock().unwrap();
        set(&mut m.toast);
        m.toast.changed.send_replace(());
    }

    /// The button of toast `seq` was pressed: it goes, a newer one stays.
    pub(super) fn used_toast(&self, seq: u64) {
        {
            let mut m = self.model.lock().unwrap();
            if m.toast.current.as_ref().is_none_or(|t| t.seq != seq) {
                return;
            }
            m.toast.current = None;
            m.toast.changed.send_replace(());
        }
        self.publish();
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
        let wait = match &undo {
            None => TOAST_FOR,
            Some(_) if label == UNDO => UNDO_TOAST_FOR,
            Some(_) => ACTION_TOAST_FOR,
        };
        let (seq, changed) = {
            let mut m = self.model.lock().unwrap();
            m.toast.seq += 1;
            let seq = m.toast.seq;
            m.toast.current = Some(Toast {
                text: text.into(),
                undo,
                label: label.into(),
                seq,
            });
            m.toast.changed.send_replace(());
            (seq, m.toast.changed.subscribe())
        };
        self.publish();
        tokio::spawn(self.clone().expire(seq, wait, changed));
    }

    /// Clears toast `seq` once it was shown for its time ([`ToastState::stays`] of `wait`), not
    /// counting the time it was held.
    async fn expire(self: Arc<Self>, seq: u64, wait: Duration, mut changed: watch::Receiver<()>) {
        let mut shown = Duration::ZERO;
        let mut waited = false;
        loop {
            let (held, stays) = {
                let m = self.model.lock().unwrap();
                if m.toast.current.as_ref().is_none_or(|t| t.seq != seq) {
                    return;
                }
                (m.toast.held(), m.toast.stays(wait))
            };
            if held {
                waited = true;
                if changed.changed().await.is_err() {
                    return;
                }
                continue;
            }
            if std::mem::take(&mut waited) {
                shown = shown.min(stays.saturating_sub(LEFT_AFTER_HOLD));
            }
            let since = tokio::time::Instant::now();
            tokio::select! {
                _ = tokio::time::sleep(stays.saturating_sub(shown)) => break,
                r = changed.changed() => {
                    if r.is_err() {
                        return;
                    }
                    shown += since.elapsed();
                }
            }
        }
        self.model.lock().unwrap().toast.current = None;
        self.publish();
    }

    /// A failed write: a dead session signs out, anything else shows `text` (or only
    /// publishes without one). Its "Try again." goes when Slack refused ([`try_again`]).
    pub(crate) fn write_failed(self: &Arc<Self>, e: slack_api::Error, text: Option<&str>) {
        match (e, text) {
            (e @ slack_api::Error::InvalidAuth, _) => self.fail(e.into()),
            (e, Some(text)) => match text.strip_suffix(" Try again.") {
                Some(why) => self.toast(try_again(&e, why), None),
                None => self.toast(text, None),
            },
            (_, None) => self.publish(),
        }
    }
}
